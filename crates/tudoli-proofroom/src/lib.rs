//! Proofroom sync for Tudoli.
//!
//! Proofroom is the review tool for game assets. Agents put the Tudoli reference (e.g. `WEB-12`)
//! on the Proofroom task; this crate polls Proofroom's change feed (`GET /api/agent/sync`) with
//! an agent token and hands every page to `apply_proofroom_sync` in `tudoli-core`, which moves
//! the Tudoli task to Review / back to the agent queue with the reviewer's comments / Done.
//! The token lives in the OS keychain; the URL in the `proofroom.config` setting.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tudoli_core::service_proofroom::{CURSOR_KEY, LAST_SYNC_KEY};
use tudoli_core::{api, Actor, Error, ProofroomFeed, ProofroomSyncResult, Result, Tudoli};

pub const SETTING_KEY: &str = "proofroom.config";

pub const METHODS: &[&str] = &[
    "proofroom_status",
    "proofroom_set_token",
    "proofroom_delete_token",
    "proofroom_test",
    "proofroom_sync",
];

pub fn handles(method: &str) -> bool {
    METHODS.contains(&method)
}

/// Settings stored in `proofroom.config` (everything except the token).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProofroomConfig {
    /// Sync in the background while the desktop app runs.
    pub enabled: bool,
    /// Proofroom address, e.g. `https://proofroom.example.com`.
    pub url: String,
    /// Minutes between background syncs.
    pub interval_min: u64,
}

impl Default for ProofroomConfig {
    fn default() -> Self {
        ProofroomConfig {
            enabled: false,
            url: String::new(),
            interval_min: 2,
        }
    }
}

impl ProofroomConfig {
    pub fn load(t: &Tudoli) -> Result<Self> {
        Ok(match t.get_setting(SETTING_KEY)? {
            Some(v) => serde_json::from_value(v)?,
            None => Self::default(),
        })
    }

    fn base(&self) -> Result<String> {
        let url = self.url.trim().trim_end_matches('/');
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(Error::validation(
                "set the Proofroom address first (Settings → Integrations → Proofroom)",
            ));
        }
        Ok(url.to_string())
    }
}

// ---------------------------------------------------------------------------------- token

pub trait TokenStore: Send + Sync {
    fn get(&self) -> Result<Option<String>>;
    fn set(&self, token: &str) -> Result<()>;
    fn delete(&self) -> Result<()>;
}

fn store_err(e: impl std::fmt::Display) -> Error {
    Error::validation(format!("system keychain error: {e}"))
}

/// The OS credential store. `$TUDOLI_PROOFROOM_TOKEN` wins when set (CI, headless machines).
pub struct KeyringStore;

impl KeyringStore {
    fn entry() -> Result<keyring::Entry> {
        keyring::Entry::new("dev.tudoli.app", "proofroom-token").map_err(store_err)
    }
}

impl TokenStore for KeyringStore {
    fn get(&self) -> Result<Option<String>> {
        if let Ok(t) = std::env::var("TUDOLI_PROOFROOM_TOKEN") {
            if !t.trim().is_empty() {
                return Ok(Some(t.trim().to_string()));
            }
        }
        match Self::entry()?.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(store_err(e)),
        }
    }

    fn set(&self, token: &str) -> Result<()> {
        Self::entry()?.set_password(token).map_err(store_err)
    }

    fn delete(&self) -> Result<()> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(store_err(e)),
        }
    }
}

/// In-memory store (tests, the browser dev bridge).
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<String>>);

impl MemoryStore {
    pub fn with(token: &str) -> Self {
        MemoryStore(Mutex::new(Some(token.to_string())))
    }
}

impl TokenStore for MemoryStore {
    fn get(&self) -> Result<Option<String>> {
        Ok(self.0.lock().expect("poisoned").clone())
    }
    fn set(&self, token: &str) -> Result<()> {
        *self.0.lock().expect("poisoned") = Some(token.to_string());
        Ok(())
    }
    fn delete(&self) -> Result<()> {
        *self.0.lock().expect("poisoned") = None;
        Ok(())
    }
}

// -------------------------------------------------------------------------------- service

pub struct ProofroomService {
    store: Arc<dyn TokenStore>,
    /// Only one sync at a time (background loop vs. "Sync now").
    running: Mutex<()>,
}

fn net_err(e: impl std::fmt::Display) -> Error {
    Error::validation(format!("Proofroom: {e}"))
}

impl ProofroomService {
    pub fn new(store: Arc<dyn TokenStore>) -> Self {
        ProofroomService {
            store,
            running: Mutex::new(()),
        }
    }

    fn token(&self) -> Result<String> {
        self.store
            .get()?
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| Error::validation("no Proofroom agent token saved yet"))
    }

    fn client() -> Result<reqwest::blocking::Client> {
        reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent("tudoli-proofroom")
            .build()
            .map_err(net_err)
    }

    fn get_json(
        &self,
        cfg: &ProofroomConfig,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value> {
        let res = Self::client()?
            .get(format!("{}{path}", cfg.base()?))
            .bearer_auth(self.token()?)
            .query(query)
            .send()
            .map_err(net_err)?;
        let status = res.status();
        let body: Value = res.json().unwrap_or(Value::Null);
        if status.as_u16() == 401 {
            return Err(Error::validation(
                "Proofroom rejected the token (create an agent token in Proofroom → Settings)",
            ));
        }
        if !status.is_success() {
            let msg = body["error"].as_str().unwrap_or("request failed");
            return Err(net_err(format!("{status}: {msg}")));
        }
        Ok(body)
    }

    /// Fetch every page of changes since the stored cursor and apply them.
    pub fn sync(&self, t: &Tudoli) -> Result<ProofroomSyncResult> {
        let _guard = self.running.lock().expect("poisoned");
        let cfg = ProofroomConfig::load(t)?;
        let mut total = ProofroomSyncResult::default();
        for _ in 0..50 {
            let since = t
                .get_setting(CURSOR_KEY)?
                .and_then(|v| v.as_str().map(str::to_string));
            let mut query = Vec::new();
            if let Some(s) = since {
                query.push(("since", s));
            }
            let page: ProofroomFeed =
                serde_json::from_value(self.get_json(&cfg, "/api/agent/sync", &query)?)
                    .map_err(|e| net_err(format!("unexpected sync response: {e}")))?;
            let more = page.more;
            let r: ProofroomSyncResult = serde_json::from_value(api::dispatch(
                t,
                &Actor::User,
                "apply_proofroom_sync",
                serde_json::to_value(&page)?,
            )?)?;
            total.linked.extend(r.linked);
            total.changes.extend(r.changes);
            total.reports.extend(r.reports);
            for u in r.unknown_refs {
                if !total.unknown_refs.contains(&u) {
                    total.unknown_refs.push(u);
                }
            }
            total.cursor = r.cursor;
            if !more {
                break;
            }
        }
        Ok(total)
    }

    pub fn status(&self, t: &Tudoli) -> Result<Value> {
        let cfg = ProofroomConfig::load(t)?;
        Ok(json!({
            "config": cfg,
            "has_token": self.store.get()?.is_some_and(|k| !k.trim().is_empty()),
            "last_sync": t.get_setting(LAST_SYNC_KEY)?,
            "cursor": t.get_setting(CURSOR_KEY)?,
        }))
    }

    pub fn call_with(&self, t: &Tudoli, method: &str, params: Value) -> Result<Value> {
        match method {
            "proofroom_status" => self.status(t),
            "proofroom_set_token" => {
                let token = params["token"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if token.len() < 8 || token.contains(char::is_whitespace) {
                    return Err(Error::validation(
                        "that does not look like a Proofroom agent token",
                    ));
                }
                self.store.set(&token)?;
                self.status(t)
            }
            "proofroom_delete_token" => {
                self.store.delete()?;
                self.status(t)
            }
            "proofroom_test" => {
                let cfg = ProofroomConfig::load(t)?;
                let me = self.get_json(&cfg, "/api/agent/whoami", &[])?;
                Ok(json!({ "ok": true, "agent": me["agent"]["name"] }))
            }
            "proofroom_sync" => Ok(serde_json::to_value(self.sync(t)?)?),
            other => Err(Error::validation(format!("unknown method '{other}'"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tudoli_core::{NewTask, StatusCategory};

    /// Fake Proofroom: two pages, checks the token and the cursor.
    fn fake_proofroom(reference: String) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", server.server_addr().to_ip().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..2 {
                let req = server.recv().unwrap();
                let auth = req
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Authorization"))
                    .map(|h| h.value.to_string())
                    .unwrap_or_default();
                assert_eq!(auth, "Bearer pr_test_token");
                seen.push(req.url().to_string());
                let body = if seen.len() == 1 {
                    json!({ "cursor": "2026-01-01T00:00:00.000Z", "more": true, "reports": [], "tasks": [{
                        "id": 3, "external_ref": reference, "project": { "slug": "g", "name": "G" },
                        "title": "Ikona", "status": "in_review", "version": 1, "verdict": "pending",
                        "url": "http://pr/t/3", "feedback": []
                    }] })
                } else {
                    json!({ "cursor": "2026-01-02T00:00:00.000Z", "more": false, "reports": [], "tasks": [{
                        "id": 3, "external_ref": reference, "project": { "slug": "g", "name": "G" },
                        "title": "Ikona", "status": "in_game", "version": 1, "verdict": "approved",
                        "url": "http://pr/t/3", "feedback": []
                    }] })
                };
                req.respond(
                    tiny_http::Response::from_string(body.to_string()).with_header(
                        "Content-Type: application/json"
                            .parse::<tiny_http::Header>()
                            .unwrap(),
                    ),
                )
                .unwrap();
            }
            seen
        });
        (addr, handle)
    }

    #[test]
    fn sync_pages_through_the_feed() {
        let t = Tudoli::open_in_memory().unwrap();
        let task = t
            .create_task(
                &Actor::User,
                NewTask {
                    title: "Ikona".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let (url, server) = fake_proofroom(task.reference.clone());
        t.set_setting(
            &Actor::User,
            SETTING_KEY,
            json!({ "enabled": true, "url": format!("{url}/"), "interval_min": 2 }),
        )
        .unwrap();
        let svc = ProofroomService::new(Arc::new(MemoryStore::with("pr_test_token")));
        let res = svc.sync(&t).unwrap();
        let seen = server.join().unwrap();
        assert_eq!(seen[0], "/api/agent/sync");
        assert!(
            seen[1].contains("since=2026-01-01T00%3A00%3A00.000Z"),
            "{}",
            seen[1]
        );
        assert_eq!(res.changes.len(), 2);
        assert_eq!(res.cursor.as_deref(), Some("2026-01-02T00:00:00.000Z"));
        let now = t.get_task(&Actor::User, &task.reference).unwrap().task;
        assert_eq!(now.category, StatusCategory::Done);
        let status = svc.call_with(&t, "proofroom_status", Value::Null).unwrap();
        assert_eq!(status["has_token"], true);
        assert_eq!(status["last_sync"]["changes"], 1);
    }

    #[test]
    fn missing_configuration_is_explained() {
        let t = Tudoli::open_in_memory().unwrap();
        let svc = ProofroomService::new(Arc::new(MemoryStore::default()));
        let err = svc.sync(&t).unwrap_err().to_string();
        assert!(err.contains("Proofroom address"), "{err}");
        assert!(svc
            .call_with(&t, "proofroom_set_token", json!({ "token": "short" }))
            .is_err());
    }
}
