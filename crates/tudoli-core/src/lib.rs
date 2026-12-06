//! Tudoli core: storage, domain logic and the agent-facing API shared by the desktop app,
//! the `tudoli` CLI and the MCP server. All front ends operate on the same SQLite database.

pub mod api;
pub mod dates;
pub mod db;
pub mod error;
pub mod models;
pub mod quickadd;
pub mod recurrence;
pub mod repo;
pub mod runner;
mod service;
pub mod templates;
pub mod tools;

pub use error::{Error, ErrorBody, Result};
pub use models::*;
pub use service::{canonical_path, execute_run, tool_dirs, Tudoli};

/// Setting keys and the link system name used by the Proofroom sync.
pub mod service_proofroom {
    pub use crate::service::proofroom::{CURSOR_KEY, LAST_REPORT_KEY, LAST_SYNC_KEY, SYSTEM};
}
