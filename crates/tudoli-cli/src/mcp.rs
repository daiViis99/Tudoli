//! Model Context Protocol server over stdio (newline-delimited JSON-RPC 2.0).
//!
//! Every tool maps onto a method of `tudoli_core::api::dispatch`, so agents get exactly the
//! same behaviour (and permission checks) as the CLI and the desktop app.

use std::io::{BufRead, Write};

use serde_json::{json, Value};
use tudoli_core::tools::{tools, Tool};
use tudoli_core::{api, validate_agent_name, Actor, Error, Result, Tudoli};

use crate::instructions;

const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn sanitize_agent_name(raw: &str) -> String {
    let name: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches('-').to_string();
    if validate_agent_name(&name).is_ok() {
        name
    } else {
        "mcp-client".into()
    }
}

struct Server {
    t: Tudoli,
    actor: Actor,
    fixed_agent: bool,
    project: Option<String>,
    tools: Vec<Tool>,
}

impl Server {
    fn handle(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id").cloned();
        let method = msg
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        // Notifications (no id) never get a response.
        let id = id?;
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(self.list_tools()),
            "tools/call" => Ok(self.call_tool(&params)),
            "resources/list" => Ok(json!({ "resources": [] })),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err((code, message)) => {
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
            }
        })
    }

    fn initialize(&mut self, params: &Value) -> Value {
        if !self.fixed_agent {
            if let Some(name) = params.pointer("/clientInfo/name").and_then(Value::as_str) {
                self.actor = Actor::Agent(sanitize_agent_name(name));
            }
        }
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let version = PROTOCOL_VERSIONS
            .iter()
            .find(|v| **v == requested)
            .copied()
            .unwrap_or(PROTOCOL_VERSIONS[1]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "tudoli", "title": "Tudoli", "version": env!("CARGO_PKG_VERSION") },
            "instructions": instructions::mcp(self.project.as_deref(), &self.actor.to_string()),
        })
    }

    fn list_tools(&self) -> Value {
        let tools: Vec<Value> = self
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "title": t.title,
                    "description": t.description,
                    "inputSchema": (t.schema)(),
                    "annotations": {
                        "title": t.title,
                        "readOnlyHint": t.read_only,
                        "destructiveHint": t.destructive,
                        "idempotentHint": t.read_only,
                        "openWorldHint": false
                    }
                })
            })
            .collect();
        json!({ "tools": tools })
    }

    fn call_tool(&self, params: &Value) -> Value {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if !args.is_object() {
            args = json!({});
        }
        let outcome = match self.tools.iter().find(|t| t.name == name) {
            None => Err(Error::validation(format!("unknown tool '{name}'"))),
            Some(tool) => {
                let obj = args.as_object_mut().expect("object");
                match obj.get("project").and_then(Value::as_str) {
                    Some("*") | Some("") => {
                        obj.remove("project");
                    }
                    None if tool.default_project && !obj.contains_key("parent") => {
                        if let Some(p) = &self.project {
                            obj.insert("project".into(), json!(p));
                        }
                    }
                    _ => {}
                }
                api::dispatch(&self.t, &self.actor, tool.method, args)
            }
        };
        match outcome {
            Ok(value) => {
                let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                let structured = if value.is_object() {
                    value
                } else {
                    json!({ "result": value })
                };
                json!({ "content": [{ "type": "text", "text": text }], "structuredContent": structured, "isError": false })
            }
            Err(e) => {
                let body = json!({ "error": e.to_json() });
                json!({ "content": [{ "type": "text", "text": body.to_string() }], "isError": true })
            }
        }
    }
}

pub fn run(t: Tudoli, agent: Option<String>, project: Option<String>) -> Result<()> {
    let fixed_agent = agent.as_deref().is_some_and(|a| !a.is_empty());
    let actor = match agent.filter(|a| !a.is_empty()) {
        Some(a) => Actor::Agent(sanitize_agent_name(a.strip_prefix("agent:").unwrap_or(&a))),
        None => Actor::Agent("mcp-client".into()),
    };
    let mut server = Server {
        t,
        actor,
        fixed_agent,
        project,
        tools: tools(),
    };
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let responses: Vec<Value> = match serde_json::from_str::<Value>(&line) {
            Ok(Value::Array(batch)) => batch.iter().filter_map(|m| server.handle(m)).collect(),
            Ok(msg) => server.handle(&msg).into_iter().collect(),
            Err(e) => vec![
                json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("parse error: {e}") } }),
            ],
        };
        for r in responses {
            writeln!(stdout, "{r}")?;
        }
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_client_names() {
        assert_eq!(sanitize_agent_name("Claude Code"), "claude-code");
        assert_eq!(sanitize_agent_name("cursor-vscode"), "cursor-vscode");
        assert_eq!(sanitize_agent_name("!!!"), "mcp-client");
    }
}
