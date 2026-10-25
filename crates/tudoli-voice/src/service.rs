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
    "voice_summarize_plan",
    "voice_speak",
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
            "voice_speak" => {
                let text = require_str(&params, "text")?;
                let text: String = text.chars().take(4000).collect();
                if text.trim().is_empty() {
                    return Err(Error::validation("nothing to read aloud"));
                }
                let ai = OpenAi::new(self.key()?)?;
                let audio = ai.speech(&text, cfg)?;
                Ok(json!({
                    "audio_b64": base64::engine::general_purpose::STANDARD.encode(audio),
                    "mime": "audio/mpeg",
                }))
            }
            "voice_summarize_plan" => {
                let task = require_str(&params, "task")?;
                let goal = exec("get_task", json!({ "ref": task }))?;
                let run = match params.get("run").and_then(Value::as_i64) {
                    Some(id) => exec("get_run", json!({ "id": id })).ok(),
                    None => None,
                };
                let facts = plan_facts(&goal, run.as_ref());
                let steps = goal["subtasks"].as_array().map_or(0, Vec::len);
                let system = "You are the voice assistant of a task manager. An AI agent has just planned a goal \
for the user by reading their repository and creating the steps in the task list. Summarize the result for the user: \
what the plan is, the order of the steps and what depends on what, and any risks or questions the agent raised. \
Two to four short sentences, read aloud: no markdown, no lists, no task ids spelled out. Use only the facts given. \
If the run failed or created no steps, say so plainly. Reply in the language the goal is written in.";
                let ai = OpenAi::new(self.key()?)?;
                let summary = ai.complete(system, &facts, cfg)?;
                Ok(json!({ "summary": summary, "steps": steps }))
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

/// The facts a planning summary is based on: goal, steps with their dependencies, the agent's note.
fn plan_facts(goal: &Value, run: Option<&Value>) -> String {
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let mut out = format!("Goal: {}\n", text(goal, "title"));
    if let Some(r) = run {
        out.push_str(&format!(
            "Planning run: agent {} — {}{}\n",
            text(r, "agent"),
            text(r, "status"),
            r["error"]
                .as_str()
                .map(|e| format!(" ({e})"))
                .unwrap_or_default()
        ));
    }
    let steps = goal["subtasks"].as_array().cloned().unwrap_or_default();
    if steps.is_empty() {
        out.push_str("No steps were created.\n");
    }
    for (i, s) in steps.iter().enumerate() {
        let deps: Vec<String> = s["blocked_by"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|d| d.as_str())
                    .filter_map(|d| {
                        steps
                            .iter()
                            .position(|x| x["ref"].as_str() == Some(d))
                            .map(|n| (n + 1).to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push_str(&format!("{}. {}", i + 1, text(s, "title")));
        if !deps.is_empty() {
            out.push_str(&format!(" (after step {})", deps.join(", ")));
        }
        let d = text(s, "description");
        if !d.trim().is_empty() {
            out.push_str(&format!(" — {}", d.trim().replace('\n', " ")));
        }
        out.push('\n');
    }
    if let Some(c) = goal["comments"].as_array().and_then(|c| c.last()) {
        out.push_str(&format!("Agent's note: {}\n", text(c, "body")));
    }
    out
}
