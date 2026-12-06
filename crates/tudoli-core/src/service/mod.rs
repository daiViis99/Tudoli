//! The `Tudoli` facade: every front end (desktop app, CLI, MCP server) goes through it.
//! Each mutating call takes an [`Actor`], checks agent permissions, writes, and appends an
//! entry to the `events` table (audit log + change feed) in one transaction.

mod agents;
mod dayplan;
mod deps;
mod habits;
mod misc;
mod projects;
pub mod proofroom;
mod review;
mod runs;

pub use runs::{execute_run, tool_dirs};

pub use projects::canonical as canonical_path;
mod tasks;

use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::db::{self, ts};
use crate::error::{Error, Result};
use crate::models::{Actor, AgentPolicy, Capability, Event};

pub struct Tudoli {
    conn: Connection,
    path: Option<std::path::PathBuf>,
}

impl Tudoli {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Tudoli {
            conn: db::open(path)?,
            path: Some(path.to_path_buf()),
        })
    }

    pub fn open_default() -> Result<Self> {
        Self::open(&db::default_db_path())
    }

    pub fn open_in_memory() -> Result<Self> {
        Ok(Tudoli {
            conn: db::open_in_memory()?,
            path: None,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Raw connection (read-only use in tests and tools).
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Latest event sequence number; changes whenever anything is modified.
    pub fn last_seq(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(MAX(seq), 0) FROM events", [], |r| r.get(0))?)
    }

    /// Check that `actor` may perform `cap` (optionally within a project).
    /// Agents are registered/touched on first use.
    pub(crate) fn authorize(
        &self,
        actor: &Actor,
        cap: Capability,
        project_id: Option<i64>,
    ) -> Result<()> {
        let Actor::Agent(name) = actor else {
            return Ok(());
        };
        self.touch_agent(name)?;
        let policy = self.agent_policy(name)?;
        if !policy.permissions.allows(cap) {
            return Err(Error::PermissionDenied {
                agent: name.clone(),
                action: cap.as_str().to_string(),
            });
        }
        if let (Some(scope), Some(pid)) = (&policy.projects, project_id) {
            let key: String =
                self.conn
                    .query_row("SELECT key FROM projects WHERE id = ?1", [pid], |r| {
                        r.get(0)
                    })?;
            if !scope.iter().any(|k| k.eq_ignore_ascii_case(&key)) {
                return Err(Error::PermissionDenied {
                    agent: name.clone(),
                    action: format!("{} in project {key}", cap.as_str()),
                });
            }
        }
        Ok(())
    }

    /// Project keys an agent is restricted to (`None` = unrestricted).
    pub(crate) fn scope_for(&self, actor: &Actor) -> Result<Option<Vec<String>>> {
        match actor {
            Actor::User => Ok(None),
            Actor::Agent(name) => Ok(self.agent_policy(name)?.projects),
        }
    }

    fn touch_agent(&self, name: &str) -> Result<()> {
        let now = ts(Utc::now());
        self.conn.execute(
            "INSERT INTO agents (name, permissions, first_seen, last_seen) VALUES (?1, NULL, ?2, ?2)
             ON CONFLICT(name) DO UPDATE SET last_seen = excluded.last_seen",
            params![name, now],
        )?;
        Ok(())
    }

    pub(crate) fn agent_policy(&self, name: &str) -> Result<AgentPolicy> {
        let custom: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT permissions FROM agents WHERE name = ?1",
                [name],
                |r| r.get(0),
            )
            .optional()?;
        match custom.flatten() {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => self.default_agent_policy(),
        }
    }

    pub(crate) fn emit(
        &self,
        actor: &Actor,
        action: &str,
        entity: &str,
        entity_id: Option<i64>,
        summary: impl Into<String>,
        data: Value,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO events (ts, actor, action, entity, entity_id, summary, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                ts(Utc::now()),
                actor.to_string(),
                action,
                entity,
                entity_id,
                summary.into(),
                data.to_string()
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub(crate) fn event_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Event> {
        let data: String = row.get("data")?;
        Ok(Event {
            seq: row.get("seq")?,
            ts: db::parse_ts(&row.get::<_, String>("ts")?),
            actor: row.get("actor")?,
            action: row.get("action")?,
            entity: row.get("entity")?,
            entity_id: row.get("entity_id")?,
            summary: row.get("summary")?,
            data: serde_json::from_str(&data).unwrap_or(Value::Null),
        })
    }
}

/// Run `f` atomically (committed on success, rolled back on error).
///
/// Implemented with SAVEPOINTs, so it nests: the outermost call is the real transaction and
/// inner calls (e.g. `create_plan` creating many tasks) roll back only their own work on error.
pub(crate) fn in_tx<T>(conn: &Connection, f: impl FnOnce() -> Result<T>) -> Result<T> {
    conn.execute_batch("SAVEPOINT tudoli_tx")?;
    match f() {
        Ok(out) => {
            conn.execute_batch("RELEASE tudoli_tx")?;
            Ok(out)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO tudoli_tx; RELEASE tudoli_tx");
            Err(e)
        }
    }
}

pub(crate) fn clean_opt(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}
