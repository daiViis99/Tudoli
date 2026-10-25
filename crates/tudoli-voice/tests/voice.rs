use std::sync::{Arc, Mutex};

use base64::Engine;
use serde_json::{json, Value};
use tudoli_core::*;
use tudoli_voice::*;

/// A tiny OpenAI-compatible server: scripted chat answers, fixed transcript, key check.
struct Mock {
    base_url: String,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    transcript: String,
    chat_script: Vec<Value>,
    chat_requests: Vec<Value>,
    transcription_bodies: Vec<String>,
    speech_requests: Vec<Value>,
}

fn start_mock(key: &'static str) -> Mock {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let state = Arc::new(Mutex::new(State::default()));
    let st = state.clone();
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let auth = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("Authorization"))
                .map(|h| h.value.to_string());
            let mut body = Vec::new();
            req.as_reader().read_to_end(&mut body).unwrap();
            let respond = |req: tiny_http::Request, status: u16, v: Value| {
                let _ = req.respond(
                    tiny_http::Response::from_string(v.to_string())
                        .with_status_code(status)
                        .with_header(
                            tiny_http::Header::from_bytes("Content-Type", "application/json")
                                .unwrap(),
                        ),
                );
            };
            if auth.as_deref() != Some(&format!("Bearer {key}")) {
                respond(
                    req,
                    401,
                    json!({ "error": { "message": "Incorrect API key provided" } }),
                );
                continue;
            }
            let url = req.url().to_string();
            let mut s = st.lock().unwrap();
            match (req.method().as_str(), url.as_str()) {
                ("GET", "/v1/models") => respond(
                    req,
                    200,
                    json!({ "data": [{ "id": "gpt-test" }, { "id": "whisper-1" }] }),
                ),
                ("POST", "/v1/audio/transcriptions") => {
                    s.transcription_bodies
                        .push(String::from_utf8_lossy(&body).to_string());
                    let t = s.transcript.clone();
                    respond(req, 200, json!({ "text": t }));
                }
                ("POST", "/v1/audio/speech") => {
                    s.speech_requests
                        .push(serde_json::from_slice(&body).unwrap());
                    let _ = req.respond(tiny_http::Response::from_data(b"ID3fake-mp3".to_vec()));
                }
                ("POST", "/v1/chat/completions") => {
                    let v: Value = serde_json::from_slice(&body).unwrap();
                    s.chat_requests.push(v);
                    if s.chat_script.is_empty() {
                        respond(
                            req,
                            500,
                            json!({ "error": { "message": "script exhausted" } }),
                        );
                    } else {
                        let msg = s.chat_script.remove(0);
                        respond(req, 200, json!({ "choices": [{ "message": msg }] }));
                    }
                }
                _ => respond(req, 404, json!({ "error": { "message": "not found" } })),
            }
        }
    });
    Mock {
        base_url: format!("http://127.0.0.1:{port}/v1"),
        state,
    }
}

fn tool_call(id: &str, name: &str, args: Value) -> Value {
    json!({ "role": "assistant", "content": null, "tool_calls": [
        { "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } }
    ]})
}

fn say(text: &str) -> Value {
    json!({ "role": "assistant", "content": text })
}

struct Rig {
    t: Tudoli,
    svc: VoiceService,
    mock: Mock,
}

fn rig() -> Rig {
    let t = Tudoli::open_in_memory().unwrap();
    let mock = start_mock("sk-test-key");
    t.set_setting(
        &Actor::User,
        "voice.config",
        json!({ "enabled": true, "base_url": mock.base_url, "chat_model": "gpt-test", "language": "cs" }),
    )
    .unwrap();
    let svc = VoiceService::new(Arc::new(MemoryStore::with("sk-test-key")));
    Rig { t, svc, mock }
}

fn audio_b64() -> String {
    base64::engine::general_purpose::STANDARD.encode(b"RIFFfakeaudio")
}

#[test]
fn key_management_and_connection_test() {
    let r = rig();
    assert_eq!(
        r.svc
            .call_with(&r.t, "voice_key_status", json!({}))
            .unwrap()["has_key"],
        true
    );
    let ok = r.svc.call_with(&r.t, "voice_test", json!({})).unwrap();
    assert_eq!(ok["models"], json!(["gpt-test", "whisper-1"]));

    // a wrong key is reported clearly and never echoed back
    let err = r
        .svc
        .call_with(&r.t, "voice_test", json!({ "key": "sk-wrong-key-123" }))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("API key was rejected") && !err.contains("sk-wrong"),
        "{err}"
    );

    // the key can be removed and replaced; junk is refused
    r.svc
        .call_with(&r.t, "voice_key_delete", json!({}))
        .unwrap();
    assert_eq!(
        r.svc
            .call_with(&r.t, "voice_key_status", json!({}))
            .unwrap()["has_key"],
        false
    );
    assert!(r
        .svc
        .call_with(&r.t, "voice_test", json!({}))
        .unwrap_err()
        .to_string()
        .contains("no OpenAI API key"));
    assert!(r
        .svc
        .call_with(&r.t, "voice_key_set", json!({ "key": "x y" }))
        .is_err());
    r.svc
        .call_with(&r.t, "voice_key_set", json!({ "key": "sk-test-key" }))
        .unwrap();
    assert!(r.svc.call_with(&r.t, "voice_test", json!({})).is_ok());
}

#[test]
fn spoken_command_creates_a_task_through_tool_calls() {
    let r = rig();
    {
        let mut s = r.mock.state.lock().unwrap();
        s.transcript = "přidej úkol koupit mléko na zítra".into();
        s.chat_script = vec![
            tool_call(
                "c1",
                "create_task",
                json!({ "title": "Koupit mléko", "due": "tomorrow", "priority": "high" }),
            ),
            say("Přidáno: koupit mléko na zítra."),
        ];
    }
    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "s1", "audio_b64": audio_b64(), "mime": "audio/webm;codecs=opus", "context": { "view": "Inbox", "project": "INBOX" } }),
        )
        .unwrap();
    assert_eq!(res["transcript"], "přidej úkol koupit mléko na zítra");
    assert_eq!(res["outcome"]["status"], "reply");
    assert_eq!(res["outcome"]["text"], "Přidáno: koupit mléko na zítra.");
    assert_eq!(res["outcome"]["actions"][0]["tool"], "create_task");
    assert_eq!(res["outcome"]["actions"][0]["ok"], true);

    let tasks =
        r.t.list_tasks(&Actor::User, &TaskFilter::default())
            .unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Koupit mléko");
    assert_eq!(tasks[0].priority, Priority::High);
    assert_eq!(tasks[0].created_by, "user", "voice acts as the user");
    assert!(tasks[0].due_at.is_some());

    let s = r.mock.state.lock().unwrap();
    // audio went to the transcription endpoint with the configured language
    let body = &s.transcription_bodies[0];
    assert!(
        body.contains("name=\"model\"")
            && body.contains("whisper-1")
            && body.contains("name=\"language\"")
            && body.contains("RIFFfakeaudio")
    );
    // the model saw the system prompt (with context), the transcript and our tools
    let first = &s.chat_requests[0];
    assert_eq!(first["model"], "gpt-test");
    assert!(first["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("Current project: INBOX"));
    assert_eq!(
        first["messages"][1]["content"],
        "přidej úkol koupit mléko na zítra"
    );
    let names: Vec<&str> = first["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"create_task")
            && names.contains(&"navigate")
            && names.contains(&"delete_task")
    );
    // the second request carries the tool result back to the model
    let second = &s.chat_requests[1]["messages"];
    let tool_msg = second
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap();
    assert_eq!(tool_msg["tool_call_id"], "c1");
    assert!(tool_msg["content"].as_str().unwrap().contains("INBOX-1"));
}

#[test]
fn destructive_actions_wait_for_on_screen_confirmation() {
    let r = rig();
    let task =
        r.t.create_task(
            &Actor::User,
            NewTask {
                title: "Old stuff".into(),
                ..Default::default()
            },
        )
        .unwrap();
    r.mock.state.lock().unwrap().chat_script = vec![
        tool_call("d1", "delete_task", json!({ "ref": task.reference })),
        say("Smazáno."),
    ];
    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "s2", "text": "delete the old stuff task" }),
        )
        .unwrap();
    assert_eq!(res["outcome"]["status"], "confirm");
    assert_eq!(res["outcome"]["pending"]["summary"], "Delete task INBOX-1");
    assert!(
        r.t.get_task(&Actor::User, &task.reference).is_ok(),
        "nothing deleted before confirmation"
    );

    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_confirm",
            json!({ "session_id": "s2", "approve": true }),
        )
        .unwrap();
    assert_eq!(res["outcome"]["status"], "reply");
    assert!(
        r.t.get_task(&Actor::User, &task.reference).is_err(),
        "deleted after approval"
    );

    // declining keeps the task and tells the model
    let keep =
        r.t.create_task(
            &Actor::User,
            NewTask {
                title: "Keep me".into(),
                ..Default::default()
            },
        )
        .unwrap();
    r.mock.state.lock().unwrap().chat_script = vec![
        tool_call("d2", "delete_task", json!({ "ref": keep.reference })),
        say("Dobře, nechávám."),
    ];
    r.svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "s3", "text": "delete keep me" }),
        )
        .unwrap();
    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_confirm",
            json!({ "session_id": "s3", "approve": false }),
        )
        .unwrap();
    assert_eq!(res["outcome"]["text"], "Dobře, nechávám.");
    assert!(r.t.get_task(&Actor::User, &keep.reference).is_ok());
    let last = r
        .mock
        .state
        .lock()
        .unwrap()
        .chat_requests
        .last()
        .unwrap()
        .clone();
    assert!(last["messages"].to_string().contains("declined"));

    // confirming an unknown conversation is a clear error
    assert!(r
        .svc
        .call_with(
            &r.t,
            "voice_confirm",
            json!({ "session_id": "nope", "approve": true })
        )
        .is_err());
}

#[test]
fn ui_tools_are_returned_to_the_app_and_errors_reach_the_model() {
    let r = rig();
    r.mock.state.lock().unwrap().chat_script = vec![
        json!({ "role": "assistant", "content": null, "tool_calls": [
            { "id": "a", "type": "function", "function": { "name": "navigate", "arguments": "{\"view\":\"calendar\"}" } },
            { "id": "b", "type": "function", "function": { "name": "get_task", "arguments": "{\"ref\":\"NOPE-9\"}" } },
            { "id": "c", "type": "function", "function": { "name": "set_theme", "arguments": "{\"mode\":\"dark\"}" } }
        ]}),
        say("Calendar is open, but NOPE-9 does not exist."),
    ];
    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "s4", "text": "open the calendar and show NOPE-9, dark mode" }),
        )
        .unwrap();
    let ui = res["outcome"]["ui"].as_array().unwrap();
    assert_eq!(ui[0], json!({ "kind": "navigate", "value": "calendar" }));
    assert_eq!(ui[1], json!({ "kind": "set_theme", "value": "dark" }));
    let actions = res["outcome"]["actions"].as_array().unwrap();
    assert_eq!(actions[1]["ok"], false);
    let s = r.mock.state.lock().unwrap();
    let tool_msgs: Vec<&Value> = s.chat_requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "tool")
        .collect();
    assert_eq!(tool_msgs.len(), 3);
    assert!(tool_msgs[1]["content"]
        .as_str()
        .unwrap()
        .contains("not_found"));
}

#[test]
fn conversation_memory_runaway_loops_and_misconfiguration() {
    let r = rig();
    // follow-up turns keep the history
    r.mock.state.lock().unwrap().chat_script = vec![say("One."), say("Two.")];
    r.svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "m", "text": "first" }),
        )
        .unwrap();
    r.svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "m", "text": "second" }),
        )
        .unwrap();
    {
        let s = r.mock.state.lock().unwrap();
        let msgs = s.chat_requests[1]["messages"].as_array().unwrap();
        assert_eq!(msgs.iter().filter(|m| m["role"] == "user").count(), 2);
    }
    // a model that never stops calling tools is cut off
    r.mock.state.lock().unwrap().chat_script = (0..20)
        .map(|i| tool_call(&format!("l{i}"), "list_tasks", json!({})))
        .collect();
    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "loop", "text": "go" }),
        )
        .unwrap();
    assert!(res["outcome"]["text"].as_str().unwrap().contains("stuck"));
    assert_eq!(
        r.mock
            .state
            .lock()
            .unwrap()
            .chat_requests
            .iter()
            .filter(|q| q["messages"].to_string().contains("\"go\""))
            .count(),
        tudoli_voice::assistant::MAX_STEPS
    );

    // empty transcript → nothing happens
    r.mock.state.lock().unwrap().transcript = String::new();
    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "e", "audio_b64": audio_b64() }),
        )
        .unwrap();
    assert_eq!(res["transcript"], "");
    assert!(res["outcome"].is_null());

    // refuses to send the key over plain http to a remote host
    r.t.set_setting(
        &Actor::User,
        "voice.config",
        json!({ "enabled": true, "base_url": "http://example.com/v1" }),
    )
    .unwrap();
    assert!(r
        .svc
        .call_with(&r.t, "voice_test", json!({}))
        .unwrap_err()
        .to_string()
        .contains("https://"));
    // invalid input
    assert!(r
        .svc
        .call_with(&r.t, "voice_command", json!({ "session_id": "x" }))
        .is_err());
    assert!(r
        .svc
        .call_with(&r.t, "voice_command", json!({ "text": "hi" }))
        .is_err());
}

#[test]
fn summarizes_a_plan_made_by_an_agent() {
    let r = rig();
    // the agent's plan, as `tudoli plan --into` would have created it
    let goal = api::dispatch(
        &r.t,
        &Actor::User,
        "create_task",
        json!({ "title": "Ship dark mode" }),
    )
    .unwrap();
    let goal_ref = goal["ref"].as_str().unwrap().to_string();
    api::dispatch(
        &r.t,
        &Actor::Agent("claude".into()),
        "create_plan",
        json!({ "parent": goal_ref, "steps": [
            { "title": "Design tokens", "description": "Add CSS variables" },
            { "title": "Build toggle", "depends_on": [0] }
        ]}),
    )
    .unwrap();
    api::dispatch(
        &r.t,
        &Actor::Agent("claude".into()),
        "add_comment",
        json!({ "ref": goal_ref, "body": "Tokens first, then the toggle." }),
    )
    .unwrap();
    r.mock.state.lock().unwrap().chat_script = vec![say("Two steps: tokens, then the toggle.")];
    let out = r
        .svc
        .call_with(&r.t, "voice_summarize_plan", json!({ "task": goal_ref }))
        .unwrap();
    assert_eq!(out["summary"], "Two steps: tokens, then the toggle.");
    assert_eq!(out["steps"], 2);
    let s = r.mock.state.lock().unwrap();
    let sent = s.chat_requests[0]["messages"][1]["content"]
        .as_str()
        .unwrap();
    assert!(sent.contains("2. Build toggle (after step 1)"), "{sent}");
    assert!(sent.contains("Tokens first"), "{sent}");
    assert!(
        s.chat_requests[0].get("tools").is_none(),
        "summaries use no tools"
    );
}

#[test]
fn speaks_replies_with_the_configured_openai_voice() {
    let r = rig();
    r.t.set_setting(
        &Actor::User,
        "voice.config",
        json!({ "enabled": true, "base_url": r.mock.base_url, "tts_engine": "openai",
                "tts_voice": "nova", "tts_rate": 1.25 }),
    )
    .unwrap();
    let out = r
        .svc
        .call_with(&r.t, "voice_speak", json!({ "text": "Ahoj" }))
        .unwrap();
    assert_eq!(out["mime"], "audio/mpeg");
    let audio = base64::engine::general_purpose::STANDARD
        .decode(out["audio_b64"].as_str().unwrap())
        .unwrap();
    assert_eq!(audio, b"ID3fake-mp3");
    let s = r.mock.state.lock().unwrap();
    assert_eq!(s.speech_requests[0]["voice"], "nova");
    assert_eq!(s.speech_requests[0]["speed"], 1.25);
    assert_eq!(s.speech_requests[0]["input"], "Ahoj");
    drop(s);
    assert!(r
        .svc
        .call_with(&r.t, "voice_speak", json!({ "text": "  " }))
        .is_err());
}

#[test]
fn planning_the_day_shows_the_timeline_and_applying_asks_for_nothing_extra() {
    let r = rig();
    api::dispatch(
        &r.t,
        &Actor::User,
        "create_task",
        json!({ "title": "Write report", "due": "today", "estimate_min": 45 }),
    )
    .unwrap();
    r.mock.state.lock().unwrap().chat_script = vec![
        tool_call("p1", "plan_day", json!({ "date": "tomorrow" })),
        say("Tomorrow is free."),
    ];
    let res = r
        .svc
        .call_with(
            &r.t,
            "voice_command",
            json!({ "session_id": "s9", "text": "plan my tomorrow" }),
        )
        .unwrap();
    let ui = res["outcome"]["ui"].as_array().unwrap();
    assert_eq!(ui[0]["kind"], "open_day_plan");
    assert!(ui[0]["value"].as_str().unwrap().len() == 10);
    let s = r.mock.state.lock().unwrap();
    let tool_msg = s.chat_requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap()
        .to_string();
    assert!(tool_msg.contains("blocks"), "{tool_msg}");
}
