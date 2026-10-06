use rusqlite::{params, OptionalExtension};
use serde_json::json;

use super::{in_tx, Tudoli};
use crate::db::{self, ts};
use crate::error::{Error, Result};
use crate::models::{validate_agent_name, Actor, Agent, AgentPolicy};

const DEFAULT_POLICY_KEY: &str = "agents.default_policy";

impl Tudoli {
    /// Policy applied to agents without their own permissions.
    pub fn default_agent_policy(&self) -> Result<AgentPolicy> {
        Ok(match db::get_setting_raw(&self.conn, DEFAULT_POLICY_KEY)? {
            Some(json) => serde_json::from_str(&json)?,
            None => AgentPolicy::default(),
        })
    }

    pub fn set_default_agent_policy(
        &self,
        actor: &Actor,
        policy: AgentPolicy,
    ) -> Result<AgentPolicy> {
        deny_agents(actor, "change agent permissions")?;
        in_tx(&self.conn, || {
            self.conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![DEFAULT_POLICY_KEY, serde_json::to_string(&policy)?],
            )?;
            self.emit(
                actor,
                "agent.policy_changed",
                "agent",
                None,
                "Changed default agent permissions",
                serde_json::to_value(&policy)?,
            )?;
            Ok(policy)
        })
    }

    pub fn list_agents(&self) -> Result<Vec<Agent>> {
        let default = self.default_agent_policy()?;
        let mut stmt = self.conn.prepare(
            "SELECT a.name, a.permissions, a.first_seen, a.last_seen,
               (SELECT COUNT(*) FROM tasks t JOIN statuses s ON s.id = t.status_id
                 WHERE t.claimed_by = 'agent:' || a.name AND s.category IN ('todo', 'in_progress')) AS claims
             FROM agents a ORDER BY a.last_seen DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (name, perms, first, last, claims) = row?;
            let custom = perms.is_some();
            let policy = match perms {
                Some(p) => serde_json::from_str(&p)?,
                None => default.clone(),
            };
            out.push(Agent {
                name,
                policy,
                custom,
                first_seen: db::parse_ts(&first),
                last_seen: db::parse_ts(&last),
                active_claims: claims,
            });
        }
        Ok(out)
    }

    pub fn get_agent(&self, name: &str) -> Result<Agent> {
        let name = name.strip_prefix("agent:").unwrap_or(name);
        self.list_agents()?
            .into_iter()
            .find(|a| a.name == name)
            .ok_or_else(|| Error::not_found(format!("agent '{name}'")))
    }

    /// Give an agent its own policy (`None` = fall back to the default policy).
    /// Registers the agent if it has never connected.
    pub fn set_agent_policy(
        &self,
        actor: &Actor,
        name: &str,
        policy: Option<AgentPolicy>,
    ) -> Result<Agent> {
        deny_agents(actor, "change agent permissions")?;
        let name = name.strip_prefix("agent:").unwrap_or(name).trim();
        validate_agent_name(name)?;
        in_tx(&self.conn, || {
            let now = ts(chrono::Utc::now());
            let perms = policy.as_ref().map(serde_json::to_string).transpose()?;
            self.conn.execute(
                "INSERT INTO agents (name, permissions, first_seen, last_seen) VALUES (?1, ?2, ?3, ?3)
                 ON CONFLICT(name) DO UPDATE SET permissions = excluded.permissions",
                params![name, perms, now],
            )?;
            self.emit(
                actor,
                "agent.policy_changed",
                "agent",
                None,
                format!("Changed permissions of agent {name}"),
                json!({ "agent": name, "policy": policy }),
            )?;
            Ok(())
        })?;
        self.get_agent(name)
    }

    /// Forget an agent (its history in the activity log is kept).
    pub fn remove_agent(&self, actor: &Actor, name: &str) -> Result<()> {
        deny_agents(actor, "remove agents")?;
        let name = name.strip_prefix("agent:").unwrap_or(name);
        let existed: Option<String> = self
            .conn
            .query_row("SELECT name FROM agents WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()?;
        if existed.is_none() {
            return Err(Error::not_found(format!("agent '{name}'")));
        }
        in_tx(&self.conn, || {
            self.conn
                .execute("DELETE FROM agents WHERE name = ?1", [name])?;
            self.emit(
                actor,
                "agent.removed",
                "agent",
                None,
                format!("Removed agent {name}"),
                json!({ "agent": name }),
            )?;
            Ok(())
        })
    }
}

fn deny_agents(actor: &Actor, what: &str) -> Result<()> {
    match actor {
        Actor::User => Ok(()),
        Actor::Agent(name) => Err(Error::PermissionDenied {
            agent: name.clone(),
            action: what.to_string(),
        }),
    }
}
