//! JSON facade used by the desktop app (Tauri) and the browser dev bridge: `voice_*` methods.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use tudoli_core::{Error, Result, Tudoli};

use crate::assistant::{Context, Exec, Session};
use crate::backend::{Backend, OpenAi};
use crate::config::VoiceConfig;
use crate::secret::SecretStore;

const SESSION_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_SESSIONS: usize = 8;
const MAX_AUDIO_BYTES: usize = 24 * 1024 * 1024;

pub const METHODS: &[&str] = &[
    "voice_key_status",
    "voice_key_set",
    "voice_key_delete",
    "voice_test",
    "voice_command",
    "voice_confirm",
    "voice_reset",
    "voice_plan",
];

pub fn handles(method: &str) -> bool {
    METHODS.contains(&method)
}

pub struct VoiceService {
    store: Arc<dyn SecretStore>,
    sessions: Mutex<HashMap<String, Session>>,
    /// Test hook: use this backend instead of the HTTP one.
    backend_override: Mutex<Option<Arc<dyn Backend + Send + Sync>>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CommandParams {
    session_id: String,
    text: Option<String>,
    audio_b64: Option<String>,
    mime: Option<String>,
    context: Context,
}

fn require_str(p: &Value, key: &str) -> Result<String> {
    p.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| Error::validation(format!("missing parameter '{key}'")))
}

impl VoiceService {
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        VoiceService {
            store,
            sessions: Mutex::new(HashMap::new()),
            backend_override: Mutex::new(None),
        }
    }

    #[doc(hidden)]
    pub fn set_backend_for_tests(&self, backend: Arc<dyn Backend + Send + Sync>) {
        *self.backend_override.lock().expect("poisoned") = Some(backend);
    }

    fn key(&self) -> Result<String> {
        self.store
            .get()?
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| {
                Error::validation("no OpenAI API key is set — add it in Settings → Voice")
            })
    }

    fn with_backend<T>(&self, f: impl FnOnce(&dyn Backend) -> Result<T>) -> Result<T> {
        if let Some(b) = self.backend_override.lock().expect("poisoned").clone() {
            return f(b.as_ref());
        }
        let ai = OpenAi::new(self.key()?)?;
        f(&ai)
    }

    fn gc(sessions: &mut HashMap<String, Session>) {
        sessions.retain(|_, s| s.last_used.elapsed() < SESSION_TTL);
        while sessions.len() > MAX_SESSIONS {
            if let Some(oldest) = sessions
                .iter()
                .min_by_key(|(_, s)| s.last_used)
                .map(|(k, _)| k.clone())
            {
                sessions.remove(&oldest);
            }
        }
    }

    /// Handle one `voice_*` method. `exec` runs Tudoli API calls as the user.
    pub fn call(
        &self,
        method: &str,
        params: Value,
        cfg: &VoiceConfig,
        exec: Exec,
    ) -> Result<Value> {
        match method {
            "voice_key_status" => {
                Ok(json!({ "has_key": self.store.get()?.is_some_and(|k| !k.trim().is_empty()) }))
            }
            "voice_key_set" => {
                let key = require_str(&params, "key")?;
                let key = key.trim();
                if key.len() < 8 || key.contains(char::is_whitespace) {
                    return Err(Error::validation("that does not look like an API key"));
                }
                self.store.set(key)?;
                Ok(json!({ "has_key": true }))
            }
            "voice_key_delete" => {
                self.store.delete()?;
                Ok(json!({ "has_key": false }))
            }
            "voice_test" => {
                // Optionally test a key that has not been saved yet.
                let candidate = params
                    .get("key")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|k| !k.is_empty());
                let ai = OpenAi::new(match candidate {
                    Some(k) => k.to_string(),
                    None => self.key()?,
                })?;
                let models = ai.list_models(cfg)?;
                Ok(json!({ "ok": true, "models": models }))
            }
            "voice_command" => {
                let p: CommandParams =
                    serde_json::from_value(params).map_err(|e| Error::validation(e.to_string()))?;
                if p.session_id.is_empty() {
                    return Err(Error::validation("missing session_id"));
                }
                let (transcript, outcome) = self.with_backend(|backend| {
                    let transcript = match (
                        p.text.as_deref().filter(|t| !t.trim().is_empty()),
                        p.audio_b64.as_deref(),
                    ) {
                        (Some(t), _) => t.trim().to_string(),
                        (None, Some(b64)) => {
                            let audio = base64::engine::general_purpose::STANDARD
                                .decode(b64)
                                .map_err(|_| Error::validation("the audio was not valid base64"))?;
                            if audio.len() > MAX_AUDIO_BYTES {
                                return Err(Error::validation("the recording is too long"));
                            }
                            backend.transcribe(
                                &audio,
                                p.mime.as_deref().unwrap_or("audio/webm"),
                                cfg,
                            )?
                        }
                        (None, None) => {
                            return Err(Error::validation("nothing to process: no text or audio"))
                        }
                    };
                    if transcript.is_empty() {
                        return Ok((transcript, None));
                    }
                    // Run the turn without holding the sessions lock (it makes network calls).
                    let mut session = {
                        let mut sessions = self.sessions.lock().expect("poisoned");
                        Self::gc(&mut sessions);
                        sessions.remove(&p.session_id).unwrap_or_default()
                    };
                    let outcome =
                        session.handle_text(backend, cfg, exec, p.context.clone(), &transcript);
                    self.sessions
                        .lock()
                        .expect("poisoned")
                        .insert(p.session_id.clone(), session);
                    Ok((transcript, Some(outcome?)))
                })?;
                Ok(json!({ "transcript": transcript, "outcome": outcome }))
            }
            "voice_confirm" => {
                let id = require_str(&params, "session_id")?;
                let approve = params
                    .get("approve")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut session = self
                    .sessions
                    .lock()
                    .expect("poisoned")
                    .remove(&id)
                    .ok_or_else(|| {
                        Error::not_found("this voice conversation expired — say it again")
                    })?;
                let outcome =
                    self.with_backend(|backend| session.confirm(backend, cfg, exec, approve));
                self.sessions.lock().expect("poisoned").insert(id, session);
                Ok(json!({ "outcome": outcome? }))
            }
            "voice_reset" => {
                let id = require_str(&params, "session_id")?;
                self.sessions.lock().expect("poisoned").remove(&id);
                Ok(json!({ "ok": true }))
            }
            "voice_plan" => {
                let goal = require_str(&params, "goal")?;
                let project = params.get("project").and_then(Value::as_str).unwrap_or("");
                let ai = OpenAi::new(self.key()?)?;
                let system = "You break software/work goals into a small ordered plan for a task tracker. \
Return a JSON object: {\"goal\": string, \"description\": string, \"steps\": [{\"title\": string (short, imperative), \"description\": string (what to do and when it is done), \"depends_on\": [zero-based indexes of steps that must finish first], \"estimate_min\": integer}]}. \
3 to 10 steps, each small enough for one working session of a developer or an AI coding agent. Use depends_on only when order really matters. Write in the language of the goal.";
                let user = format!(
                    "Goal: {goal}\nProject: {}",
                    if project.is_empty() { "none" } else { project }
                );
                let mut plan = ai.chat_json(system, &user, cfg)?;
                plan["goal"] = json!(goal);
                if !project.is_empty() {
                    plan["project"] = json!(project);
                }
                Ok(plan)
            }
            other => Err(Error::validation(format!("unknown voice method '{other}'"))),
        }
    }

    /// Convenience for callers that have a `Tudoli` handle (the dev bridge and tests).
    pub fn call_with(&self, t: &Tudoli, method: &str, params: Value) -> Result<Value> {
        let cfg = VoiceConfig::load(t)?;
        self.call(method, params, &cfg, &mut |m, p| {
            tudoli_core::api::dispatch(t, &tudoli_core::Actor::User, m, p)
        })
    }
}
