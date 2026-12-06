//! Tiny HTTP bridge so the desktop UI can be developed in a normal browser
//! (`pnpm dev:web`). Listens on 127.0.0.1 only, acts as the user, and only answers
//! requests from localhost origins.

use serde_json::{json, Value};
use tiny_http::{Header, Method, Response, Server};
use tudoli_core::{api, Actor, Error, Result, Tudoli};

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn allowed_origin(origin: &str) -> bool {
    let rest = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .unwrap_or("");
    let host = rest.split(':').next().unwrap_or("");
    matches!(
        host,
        "localhost" | "127.0.0.1" | "[::1]" | "tauri.localhost"
    )
}

#[cfg(feature = "voice")]
fn voice_service() -> tudoli_voice::VoiceService {
    use std::sync::Arc;
    let store = match std::env::var("TUDOLI_OPENAI_API_KEY") {
        Ok(k) if !k.trim().is_empty() => tudoli_voice::MemoryStore::with(k.trim()),
        _ => tudoli_voice::MemoryStore::new(),
    };
    tudoli_voice::VoiceService::new(Arc::new(store))
}

/// Proofroom in the dev bridge: the token lives in memory / $TUDOLI_PROOFROOM_TOKEN.
fn proofroom_service() -> tudoli_proofroom::ProofroomService {
    use std::sync::Arc;
    let store = match std::env::var("TUDOLI_PROOFROOM_TOKEN") {
        Ok(k) if !k.trim().is_empty() => tudoli_proofroom::MemoryStore::with(k.trim()),
        _ => tudoli_proofroom::MemoryStore::default(),
    };
    tudoli_proofroom::ProofroomService::new(Arc::new(store))
}

pub fn run(t: Tudoli, port: u16) -> Result<()> {
    let proofroom = proofroom_service();
    #[cfg(feature = "voice")]
    let voice = voice_service();
    let server = Server::http(("127.0.0.1", port))
        .map_err(|e| Error::Io(std::io::Error::other(e.to_string())))?;
    eprintln!(
        "Tudoli dev bridge on http://127.0.0.1:{port} (db: {})",
        t.path()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    );
    for mut req in server.incoming_requests() {
        let origin = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Origin"))
            .map(|h| h.value.as_str().to_string());
        if let Some(o) = &origin {
            if !allowed_origin(o) {
                let _ =
                    req.respond(Response::from_string("forbidden origin").with_status_code(403));
                continue;
            }
        }
        let cors = |r: Response<std::io::Cursor<Vec<u8>>>| {
            let r = r
                .with_header(header("Content-Type", "application/json"))
                .with_header(header("Access-Control-Allow-Methods", "POST, OPTIONS"))
                .with_header(header("Access-Control-Allow-Headers", "Content-Type"));
            match &origin {
                Some(o) => r.with_header(header("Access-Control-Allow-Origin", o)),
                None => r,
            }
        };
        if *req.method() == Method::Options {
            let _ = req.respond(cors(Response::from_string("")));
            continue;
        }
        if *req.method() != Method::Post || req.url() != "/call" {
            let _ = req.respond(cors(
                Response::from_string(r#"{"error":"POST /call"}"#).with_status_code(404),
            ));
            continue;
        }
        let mut body = String::new();
        let _ = req.as_reader().read_to_string(&mut body);
        let (status, out) = match serde_json::from_str::<Value>(&body) {
            Ok(v) => {
                let method = v
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let params = v.get("params").cloned().unwrap_or(Value::Null);
                #[cfg(feature = "voice")]
                let outcome = if tudoli_proofroom::handles(&method) {
                    proofroom.call_with(&t, &method, params)
                } else if tudoli_voice::handles(&method) {
                    voice.call_with(&t, &method, params)
                } else {
                    api::dispatch(&t, &Actor::User, &method, params)
                };
                #[cfg(not(feature = "voice"))]
                let outcome = if tudoli_proofroom::handles(&method) {
                    proofroom.call_with(&t, &method, params)
                } else {
                    api::dispatch(&t, &Actor::User, &method, params)
                };
                match outcome {
                    Ok(result) => (200, json!({ "ok": result })),
                    Err(e) => (200, json!({ "error": e.to_json() })),
                }
            }
            Err(e) => (
                400,
                json!({ "error": { "code": "invalid_input", "message": e.to_string() } }),
            ),
        };
        let _ = req.respond(cors(
            Response::from_string(out.to_string()).with_status_code(status),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn origins() {
        assert!(super::allowed_origin("http://localhost:1420"));
        assert!(super::allowed_origin("http://127.0.0.1:5173"));
        assert!(!super::allowed_origin("https://evil.example"));
        assert!(!super::allowed_origin("http://localhost.evil.example"));
    }
}
