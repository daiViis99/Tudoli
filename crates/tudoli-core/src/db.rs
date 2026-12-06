use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{Error, Result};

const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001_init.sql"),
    include_str!("../migrations/002_deps.sql"),
    include_str!("../migrations/003_review.sql"),
    include_str!("../migrations/004_runs.sql"),
    include_str!("../migrations/005_run_purpose.sql"),
    include_str!("../migrations/006_project_kind.sql"),
    include_str!("../migrations/007_habits.sql"),
    include_str!("../migrations/008_external_links.sql"),
];

pub const INBOX_KEY: &str = "INBOX";

/// Location of the database: `$TUDOLI_DB`, else `<data dir>/tudoli/tudoli.db`.
pub fn default_db_path() -> PathBuf {
    if let Some(p) = std::env::var_os("TUDOLI_DB").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    dirs::data_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tudoli")
        .join("tudoli.db")
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(())
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let target = MIGRATIONS.len() as i64;
    if version > target {
        return Err(Error::validation(format!(
            "database schema v{version} is newer than this Tudoli build (v{target}); please upgrade"
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        if i == 0 {
            seed(&tx)?;
        }
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    repair_deps_table(conn)?;
    Ok(())
}

/// A database whose `task_deps` table does not have the expected columns (left over from an
/// unreleased schema) would break every task query. Dependencies are the only data in it, so
/// recreate the table instead of failing to start.
fn repair_deps_table(conn: &Connection) -> Result<()> {
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('task_deps')")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let ok = ["task_id", "blocked_by_id", "created_at"]
        .iter()
        .all(|c| columns.iter().any(|x| x == c));
    if columns.is_empty() || ok {
        return Ok(());
    }
    conn.execute_batch(
        "DROP TABLE task_deps;
         CREATE TABLE task_deps (
             task_id       INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
             blocked_by_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
             created_at    TEXT NOT NULL,
             PRIMARY KEY (task_id, blocked_by_id),
             CHECK (task_id != blocked_by_id)
         );
         CREATE INDEX IF NOT EXISTS idx_task_deps_blocker ON task_deps(blocked_by_id);",
    )?;
    Ok(())
}

fn seed(conn: &Connection) -> Result<()> {
    let now = ts(Utc::now());
    let statuses: [(&str, &str, &str); 6] = [
        ("Backlog", "todo", "#94a3b8"),
        ("Todo", "todo", "#64748b"),
        ("In Progress", "in_progress", "#3b82f6"),
        ("Review", "in_progress", "#a855f7"),
        ("Done", "done", "#22c55e"),
        ("Cancelled", "cancelled", "#ef4444"),
    ];
    for (i, (name, cat, color)) in statuses.iter().enumerate() {
        conn.execute(
            "INSERT INTO statuses (project_id, name, category, color, position) VALUES (NULL, ?1, ?2, ?3, ?4)",
            params![name, cat, color, i as f64],
        )?;
    }
    conn.execute(
        "INSERT INTO projects (name, key, description, color, icon, position, created_at, updated_at)
         VALUES ('Inbox', ?1, 'Tasks without a project', '#64748b', 'inbox', 0, ?2, ?2)",
        params![INBOX_KEY, now],
    )?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('ui.default_status', '\"Todo\"')",
        [],
    )?;
    Ok(())
}

/// Canonical timestamp format stored in the database (lexicographically sortable).
pub fn ts(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn parse_ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_default()
}

pub fn parse_ts_opt(s: Option<String>) -> Option<DateTime<Utc>> {
    s.as_deref().map(parse_ts)
}

pub fn get_setting_raw(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}
