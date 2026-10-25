//! The voice assistant: a tool-calling conversation over Tudoli's own tool definitions.
//!
//! The model sees the same tools agents get over MCP (plus a few voice-only ones for navigation,
//! running agents and the review inbox). Tool calls run as the **user**, so "full voice control"
//! really is full — except that anything destructive or costly (deleting, cancelling runs,
//! starting an agent, approving proposals) must be confirmed on screen first.

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use chrono::{Datelike, Local};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tudoli_core::tools::{tools, Tool};
use tudoli_core::{api, Error, Result};

use crate::backend::Backend;
use crate::config::VoiceConfig;

pub const MAX_STEPS: usize = 8;
const MAX_HISTORY: usize = 30;
const MAX_RESULT_CHARS: usize = 6000;

/// Where the user is in the app, so "this task" and "add a task" make sense.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Context {
    /// Project key of the current view.
    pub project: Option<String>,
    /// Human description of the current view ("Today", "Project WEB", ...).
    pub view: Option<String>,
    /// Task reference open in the detail panel.
    pub selected: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionLog {
    pub tool: String,
    pub summary: String,
    pub ok: bool,
}

/// Something only the UI can do (the assistant just asks for it).
#[derive(Debug, Clone, Serialize)]
pub struct UiAction {
    pub kind: String,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pending {
    pub tool: String,
    pub method: String,
    pub params: Value,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    /// Final answer (spoken to the user).
    Reply {
        text: String,
        actions: Vec<ActionLog>,
        ui: Vec<UiAction>,
    },
    /// Waiting for the user to confirm a sensitive action.
    Confirm {
        pending: Pending,
        actions: Vec<ActionLog>,
        ui: Vec<UiAction>,
    },
}

#[derive(Debug, Clone)]
struct ToolCall {
    id: String,
    name: String,
    args: Value,
}

/// A conversation. Created per voice session; kept by the caller between turns.
pub struct Session {
    messages: Vec<Value>,
    queue: VecDeque<ToolCall>,
    approved: HashSet<String>,
    actions: Vec<ActionLog>,
    ui: Vec<UiAction>,
    ctx: Context,
    pub last_used: Instant,
}

impl Default for Session {
    fn default() -> Self {
        Session::new()
    }
}

fn s(desc: &str) -> Value {
    json!({ "type": "string", "description": desc })
}

fn voice_tool(
    name: &'static str,
    method: &'static str,
    title: &'static str,
    description: &'static str,
    schema: fn() -> Value,
    destructive: bool,
) -> Tool {
    Tool {
        name,
        method,
        title,
        description,
        schema,
        read_only: false,
        destructive,
        default_project: false,
    }
}

/// Tools that exist only for voice: UI control and user-only features.
fn extra_tools() -> Vec<Tool> {
    vec![
        voice_tool(
            "navigate",
            "ui:navigate",
            "Navigate",
            "Open a view in the app. `view` is one of: inbox, today, upcoming, calendar, all, queue (agent queue), habits, review (review inbox), runs (agent runs), activity, project:<KEY>, tag:<name>.",
            || json!({ "type": "object", "properties": { "view": s("View to open, e.g. today, calendar, project:WEB") }, "required": ["view"] }),
            false,
        ),
        voice_tool(
            "open_task",
            "ui:open_task",
            "Open task",
            "Show a task in the detail panel.",
            || json!({ "type": "object", "properties": { "ref": s("Task reference, e.g. WEB-12") }, "required": ["ref"] }),
            false,
        ),
        voice_tool(
            "set_theme",
            "ui:set_theme",
            "Set theme",
            "Switch the app between light and dark mode.",
            || json!({ "type": "object", "properties": { "mode": { "type": "string", "enum": ["light", "dark", "system"] } }, "required": ["mode"] }),
            false,
        ),
        voice_tool(
            "run_agent",
            "dispatch_task",
            "Run agent on task",
            "Start an AI agent (e.g. claude, codex) on a task in an isolated git worktree. Costs tokens and runs unattended, so the user must confirm.",
            || {
                json!({ "type": "object", "properties": {
                    "task": s("Task reference"),
                    "agent": s("Agent name, e.g. claude or codex"),
                    "worktree": { "type": "boolean", "description": "Use an isolated git worktree (default true)" }
                }, "required": ["task", "agent"] })
            },
            true,
        ),
        Tool {
            default_project: true,
            ..voice_tool(
                "plan_with_agent",
                "plan_with_agent",
                "Plan with agent",
                "Plan a goal by delegating to an AI agent (e.g. claude): it reads the project's repository, breaks the goal into steps with dependencies and puts the plan into Tudoli in the background. Use this for every request to plan, break down or design the work for a goal — never write the steps yourself. The user confirms on screen.",
                || {
                    json!({ "type": "object", "properties": {
                        "goal": s("The goal to plan, as a short title"),
                        "description": s("Extra context or constraints the user mentioned"),
                        "agent": s("Agent name, e.g. claude or codex"),
                        "project": s("Project key (defaults to the current project)")
                    }, "required": ["goal", "agent"] })
                },
                true,
            )
        },
        voice_tool(
            "list_runs",
            "list_runs",
            "List agent runs",
            "Recent agent runs and whether they are running, finished or failed.",
            || json!({ "type": "object", "properties": { "status": { "type": "string", "enum": ["running", "succeeded", "failed", "cancelled", "interrupted"] }, "task": s("Only runs of this task") } }),
            false,
        ),
        voice_tool(
            "cancel_run",
            "cancel_run",
            "Cancel agent run",
            "Stop a running agent.",
            || json!({ "type": "object", "properties": { "id": { "type": "integer", "description": "Run id" } }, "required": ["id"] }),
            true,
        ),
        voice_tool(
            "decide_proposal",
            "decide_proposal",
            "Approve or reject a proposal",
            "Approve or reject something in the review inbox (an agent's proposal or a finished task). Find ids with list_proposals (status pending).",
            || {
                json!({ "type": "object", "properties": {
                    "id": { "type": "integer", "description": "Proposal id" },
                    "approve": { "type": "boolean" },
                    "note": s("Reason when rejecting (the agent will read it)")
                }, "required": ["id", "approve"] })
            },
            true,
        ),
    ]
}

/// Everything the model may call.
pub fn all_tools() -> Vec<Tool> {
    let mut v: Vec<Tool> = tools()
        .into_iter()
        // Agent-only coordination tools make no sense for a human speaking.
        .filter(|t| {
            !matches!(
                t.name,
                "claim_next_task"
                    | "claim_task"
                    | "release_task"
                    | "agent_queue"
                    | "list_proposals"
            )
        })
        .collect();
    v.push(Tool {
        name: "list_proposals",
        method: "list_proposals",
        title: "Review inbox",
        description: "Items waiting in the review inbox (agents' proposals and finished tasks). Use status pending.",
        schema: || json!({ "type": "object", "properties": { "status": { "type": "string", "enum": ["pending", "approved", "rejected"] } } }),
        read_only: true,
        destructive: false,
        default_project: false,
    });
    v.extend(extra_tools());
    v
}

fn system_prompt(ctx: &Context) -> String {
    let now = Local::now();
    format!(
        "You are the voice assistant of Tudoli, a task manager for developers and their AI agents. \
The user speaks (English or Czech; transcripts may contain recognition errors) and you operate the app with tools: \
read and change tasks, plan work, schedule, review agents' work, run agents, navigate.\n\n\
Rules:\n\
- Act, don't ask, when the request is clear. Ask one short question only when something essential is ambiguous.\n\
- Reply in the user's language, in one or two short sentences — your reply is read aloud. No markdown, no lists, no task ids spelled letter by letter; say titles instead.\n\
- Task references look like WEB-12. If the user says \"this task\", use the selected task. Find tasks with list_tasks (search) when only a title is given.\n\
- Tool dates must be English or ISO: today, tomorrow 9:00, fri, +3d, next week, 2026-11-02 14:30. Translate Czech (zítra, pozítří, v pátek, příští týden) yourself.\n\
- Priorities: none, low, medium, high, urgent. Create tasks in the current project unless told otherwise.\n\
- After changing something, say what you did. Never claim success without a successful tool result; if a tool returns an error, say so briefly.\n\
- To plan or break down a goal, call plan_with_agent with the agent the user names (default claude): that agent explores the repository and creates the plan in Tudoli by itself, in the background. Do not invent the steps yourself; just say that the agent is planning and that you will summarize when it is done.\n\
- To plan the user's day call plan_day (it only proposes). Say in two or three sentences what the plan is — the key tasks and times, what did not fit, habits still due — and ask whether to put it on the calendar; call apply_day_plan only after the user agrees (pass the blocks you were shown, and `defer` for tasks the user wants moved).\n\
- Destructive or costly actions (delete, cancel a run, start an agent, approve/reject review items) are confirmed by the user on screen; just call the tool.\n\n\
Now: {} {} (UTC{}).\n\
Current view: {}. Current project: {}. Selected task: {}.",
        now.format("%Y-%m-%d %H:%M"),
        now.weekday(),
        now.format("%:z"),
        ctx.view.as_deref().unwrap_or("unknown"),
        ctx.project.as_deref().unwrap_or("none (Inbox)"),
        ctx.selected.as_deref().unwrap_or("none"),
    )
}

fn truncate(mut text: String) -> String {
    if text.len() > MAX_RESULT_CHARS {
        let mut cut = MAX_RESULT_CHARS;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("… (truncated)");
    }
    text
}

fn describe(tool: &Tool, args: &Value, result: &Result<Value>) -> String {
    match result {
        Ok(v) => {
            let r = v
                .get("ref")
                .and_then(Value::as_str)
                .or_else(|| args.get("ref").and_then(Value::as_str));
            let title = v.get("title").and_then(Value::as_str);
            match (r, title) {
                (Some(r), Some(t)) => format!("{}: {r} {t}", tool.title),
                (Some(r), None) => format!("{}: {r}", tool.title),
                _ => tool.title.to_string(),
            }
        }
        Err(e) => format!("{} failed: {e}", tool.title),
    }
}

fn confirm_summary(tool: &Tool, args: &Value) -> String {
    let get = |k: &str| {
        args.get(k).map(|v| {
            v.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string())
        })
    };
    match tool.name {
        "delete_task" => format!("Delete task {}", get("ref").unwrap_or_default()),
        "run_agent" => format!(
            "Run agent {} on {}",
            get("agent").unwrap_or_default(),
            get("task").unwrap_or_default()
        ),
        "plan_with_agent" => format!(
            "Let {} plan \"{}\" from the project repository",
            get("agent").unwrap_or_default(),
            get("goal").unwrap_or_default()
        ),
        "cancel_run" => format!("Cancel run #{}", get("id").unwrap_or_default()),
        "decide_proposal" => format!(
            "{} proposal #{}",
            if args.get("approve").and_then(Value::as_bool).unwrap_or(true) {
                "Approve"
            } else {
                "Reject"
            },
            get("id").unwrap_or_default()
        ),
        other => format!(
            "{} {}",
            tool.title,
            if args.is_object() {
                args.to_string()
            } else {
                other.to_string()
            }
        ),
    }
}

/// Parse `message.tool_calls` of an assistant message.
fn parse_tool_calls(msg: &Value) -> Vec<ToolCall> {
    msg.get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let args = c
                        .pointer("/function/arguments")
                        .and_then(Value::as_str)
                        .and_then(|a| {
                            if a.trim().is_empty() {
                                Some(json!({}))
                            } else {
                                serde_json::from_str(a).ok()
                            }
                        })
                        .unwrap_or_else(|| json!({}));
                    ToolCall {
                        id: c["id"]
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("call_{i}")),
                        name: c
                            .pointer("/function/name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        args,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Only the fields the API accepts back: responses can carry extras (`refusal`, `annotations`,
/// `audio`, ...) that the request validation rejects.
fn sanitized_assistant(message: &Value, calls: &[ToolCall]) -> Value {
    let mut stored = json!({
        "role": "assistant",
        "content": message.get("content").and_then(Value::as_str).unwrap_or("")
    });
    if !calls.is_empty() {
        stored["tool_calls"] = Value::Array(
            calls
                .iter()
                .map(|c| {
                    json!({
                        "id": c.id,
                        "type": "function",
                        "function": { "name": c.name, "arguments": c.args.to_string() }
                    })
                })
                .collect(),
        );
    }
    stored
}

pub type Exec<'a> = &'a mut dyn FnMut(&str, Value) -> Result<Value>;

impl Session {
    pub fn new() -> Self {
        Session {
            messages: Vec::new(),
            queue: VecDeque::new(),
            approved: HashSet::new(),
            actions: Vec::new(),
            ui: Vec::new(),
            ctx: Context::default(),
            last_used: Instant::now(),
        }
    }

    /// True while a confirmation is outstanding.
    pub fn awaiting_confirmation(&self) -> bool {
        !self.queue.is_empty()
    }

    fn trim_history(&mut self) {
        if self.messages.len() <= MAX_HISTORY {
            return;
        }
        let excess = self.messages.len() - MAX_HISTORY;
        self.messages.drain(1..1 + excess);
        // Never start with orphaned assistant/tool messages.
        while self.messages.len() > 1 && self.messages[1]["role"] != "user" {
            self.messages.remove(1);
        }
    }

    /// One user turn (already transcribed).
    pub fn handle_text(
        &mut self,
        backend: &dyn Backend,
        cfg: &VoiceConfig,
        exec: Exec,
        ctx: Context,
        text: &str,
    ) -> Result<Outcome> {
        if self.awaiting_confirmation() {
            // The user spoke again instead of confirming: treat it as declining.
            self.resolve_front(false)?;
            self.finish_queue(exec)?;
        }
        self.last_used = Instant::now();
        self.actions.clear();
        self.ui.clear();
        self.ctx = ctx;
        let system = json!({ "role": "system", "content": system_prompt(&self.ctx) });
        if self.messages.is_empty() {
            self.messages.push(system);
        } else {
            self.messages[0] = system;
        }
        self.trim_history();
        self.messages
            .push(json!({ "role": "user", "content": text }));
        self.run(backend, cfg, exec)
    }

    /// Answer to a `Confirm` outcome.
    pub fn confirm(
        &mut self,
        backend: &dyn Backend,
        cfg: &VoiceConfig,
        exec: Exec,
        approve: bool,
    ) -> Result<Outcome> {
        if !self.awaiting_confirmation() {
            return Err(Error::Conflict(
                "nothing is waiting for confirmation".into(),
            ));
        }
        self.last_used = Instant::now();
        self.actions.clear();
        self.ui.clear();
        self.resolve_front(approve)?;
        self.run(backend, cfg, exec)
    }

    fn resolve_front(&mut self, approve: bool) -> Result<()> {
        if approve {
            if let Some(call) = self.queue.front() {
                self.approved.insert(call.id.clone());
            }
        } else if let Some(call) = self.queue.pop_front() {
            self.messages.push(json!({
                "role": "tool",
                "tool_call_id": call.id,
                "content": json!({ "declined": true, "message": "The user declined this action." }).to_string()
            }));
            self.actions.push(ActionLog {
                tool: call.name,
                summary: "Declined by you".into(),
                ok: false,
            });
        }
        Ok(())
    }

    /// Execute queued tool calls; stop at the first one that needs confirmation.
    fn process_queue(&mut self, exec: Exec) -> Option<Pending> {
        let catalog = all_tools();
        while let Some(call) = self.queue.front().cloned() {
            let Some(tool) = catalog.iter().find(|t| t.name == call.name) else {
                self.push_tool_result(&call, json!({ "error": { "code": "unknown_tool", "message": format!("no tool named {}", call.name) } }));
                self.queue.pop_front();
                continue;
            };
            let sensitive = tool.destructive || api::is_destructive(tool.method);
            if sensitive && !self.approved.contains(&call.id) {
                return Some(Pending {
                    tool: tool.name.to_string(),
                    method: tool.method.to_string(),
                    params: call.args.clone(),
                    summary: confirm_summary(tool, &call.args),
                });
            }
            self.queue.pop_front();
            self.execute(tool, &call, exec);
        }
        None
    }

    fn execute(&mut self, tool: &Tool, call: &ToolCall, exec: Exec) {
        let mut args = if call.args.is_object() {
            call.args.clone()
        } else {
            json!({})
        };
        if let Some(kind) = tool.method.strip_prefix("ui:") {
            let value = match kind {
                "navigate" => args["view"].clone(),
                "open_task" => args["ref"].clone(),
                _ => args["mode"].clone(),
            };
            self.ui.push(UiAction {
                kind: kind.to_string(),
                value,
            });
            self.actions.push(ActionLog {
                tool: tool.name.to_string(),
                summary: tool.title.to_string(),
                ok: true,
            });
            self.push_tool_result(call, json!({ "ok": true }));
            return;
        }
        // Like the MCP server: default to the current project; "*" means all projects.
        let obj = args.as_object_mut().expect("object");
        match obj.get("project").and_then(Value::as_str) {
            Some("*") | Some("") => {
                obj.remove("project");
            }
            None if tool.default_project && !obj.contains_key("parent") => {
                if let Some(p) = &self.ctx.project {
                    obj.insert("project".into(), json!(p));
                }
            }
            _ => {}
        }
        let result = exec(tool.method, args.clone());
        if let (true, Ok(v)) = (tool.name == "plan_day", &result) {
            // Show the proposed timeline next to the spoken summary.
            self.ui.push(UiAction {
                kind: "open_day_plan".into(),
                value: v.get("date").cloned().unwrap_or(Value::Null),
            });
        }
        if let (true, Ok(v)) = (tool.name == "plan_with_agent", &result) {
            // The UI follows the planning run and asks for a summary when it finishes.
            self.ui.push(UiAction {
                kind: "track_plan".into(),
                value: json!({
                    "task": v.pointer("/task/ref").cloned().unwrap_or(Value::Null),
                    "run": v.pointer("/run/id").cloned().unwrap_or(Value::Null),
                }),
            });
        }
        self.actions.push(ActionLog {
            tool: tool.name.to_string(),
            summary: describe(tool, &args, &result),
            ok: result.is_ok(),
        });
        let content = match result {
            Ok(v) => v,
            Err(e) => json!({ "error": e.to_json() }),
        };
        self.push_tool_result(call, content);
    }

    fn push_tool_result(&mut self, call: &ToolCall, content: Value) {
        self.messages.push(json!({
            "role": "tool",
            "tool_call_id": call.id,
            "content": truncate(content.to_string())
        }));
    }

    fn finish_queue(&mut self, exec: Exec) -> Result<()> {
        // Used when the user abandons a confirmation: run whatever is safe, decline the rest.
        while let Some(pending) = self.process_queue(exec) {
            let _ = pending;
            self.resolve_front(false)?;
        }
        Ok(())
    }

    fn run(&mut self, backend: &dyn Backend, cfg: &VoiceConfig, exec: Exec) -> Result<Outcome> {
        let tool_defs: Vec<Value> = all_tools().iter().map(Tool::to_openai_function).collect();
        for _ in 0..MAX_STEPS {
            if let Some(pending) = self.process_queue(exec) {
                return Ok(Outcome::Confirm {
                    pending,
                    actions: self.actions.clone(),
                    ui: self.ui.clone(),
                });
            }
            let message = backend.chat(&self.messages, &tool_defs, cfg)?;
            let calls = parse_tool_calls(&message);
            self.messages.push(sanitized_assistant(&message, &calls));
            if calls.is_empty() {
                let text = message["content"].as_str().unwrap_or("").trim().to_string();
                return Ok(Outcome::Reply {
                    text,
                    actions: self.actions.clone(),
                    ui: self.ui.clone(),
                });
            }
            self.queue = calls.into();
        }
        // Too many rounds of tool calls: stop and say so.
        Ok(Outcome::Reply {
            text: "I got stuck in a loop and stopped. Please try again.".into(),
            actions: self.actions.clone(),
            ui: self.ui.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_catalog_is_valid_for_openai() {
        let names: Vec<&str> = all_tools().iter().map(|t| t.name).collect();
        let unique: HashSet<&&str> = names.iter().collect();
        assert_eq!(names.len(), unique.len(), "duplicate tool names");
        for t in all_tools() {
            assert!(
                t.name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{}",
                t.name
            );
            assert_eq!((t.schema)()["type"], "object", "{}", t.name);
            if !t.method.starts_with("ui:") {
                assert!(
                    api::METHODS.contains(&t.method),
                    "{} -> {}",
                    t.name,
                    t.method
                );
            }
        }
        assert!(
            names.contains(&"create_task")
                && names.contains(&"navigate")
                && names.contains(&"run_agent")
        );
        assert!(!names.contains(&"claim_next_task"));
    }

    #[test]
    fn parses_tool_calls() {
        let msg = json!({ "role": "assistant", "content": null, "tool_calls": [
            { "id": "c1", "type": "function", "function": { "name": "create_task", "arguments": "{\"title\":\"Milk\"}" } },
            { "id": "c2", "type": "function", "function": { "name": "list_tasks", "arguments": "" } }
        ]});
        let calls = parse_tool_calls(&msg);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].args["title"], "Milk");
        assert_eq!(calls[1].args, json!({}));
    }

    #[test]
    fn echoed_assistant_messages_only_contain_accepted_fields() {
        let msg = json!({ "role": "assistant", "content": null, "refusal": null, "annotations": [], "audio": null,
            "tool_calls": [{ "id": "c1", "type": "function", "index": 0, "function": { "name": "list_tasks", "arguments": "{}" } }] });
        let calls = parse_tool_calls(&msg);
        let stored = sanitized_assistant(&msg, &calls);
        let keys: Vec<&str> = stored
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys.len(), 3);
        assert!(
            keys.contains(&"role") && keys.contains(&"content") && keys.contains(&"tool_calls")
        );
        assert_eq!(stored["content"], "");
        assert_eq!(stored["tool_calls"][0]["function"]["arguments"], "{}");
        assert!(stored["tool_calls"][0].get("index").is_none());
    }

    #[test]
    fn prompt_mentions_context_and_dates() {
        let p = system_prompt(&Context {
            project: Some("WEB".into()),
            view: Some("Today".into()),
            selected: Some("WEB-3".into()),
        });
        assert!(p.contains("Current project: WEB") && p.contains("Selected task: WEB-3"));
        assert!(p.contains(&Local::now().format("%Y-%m-%d").to_string()));
    }
}
