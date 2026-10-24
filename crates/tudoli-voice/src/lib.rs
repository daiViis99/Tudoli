//! Voice control for Tudoli.
//!
//! Push-to-talk audio → speech-to-text → a tool-calling assistant that operates Tudoli through
//! the same tool definitions agents use. The user brings their own OpenAI-compatible API key,
//! stored in the OS keychain; all network calls happen here, never in the web UI.

pub mod assistant;
pub mod backend;
pub mod config;
pub mod secret;
pub mod service;

pub use assistant::{Context, Outcome, Session};
pub use backend::{Backend, OpenAi};
pub use config::VoiceConfig;
pub use secret::{KeyringStore, MemoryStore, SecretStore};
pub use service::{handles, VoiceService};
