//! Model Context Protocol server over stdio (newline-delimited JSON-RPC 2.0).
//!
//! Every tool maps onto a method of `tudoli_core::api::dispatch`, so agents get exactly the
//! same behaviour (and permission checks) as the CLI and the desktop app.

use std::io::{BufRead, Write};

use serde_json::{json, Value};
use tudoli_core::{api, validate_agent_name, Actor, Error, Result, Tudoli};

use crate::instructions;

const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

struct Tool {
    name: &'static str,
    method: &'static str,
    title: &'static str,
    description: &'static str,
    schema: fn() -> Value,
    read_only: bool,
    destructive: bool,
    /// Inject the current repository's project when the caller gives none.
    default_project: bool,
}

fn s(desc: &str) -> Value {
    json!({ "type": "string", "description": desc })
}

fn task_ref() -> Value {
    s("Task reference, e.g. \"WEB-12\" (project key + number) or a numeric id")
}

fn date(desc: &str) -> Value {
    s(&format!(
        "{desc}. Accepts ISO 8601 or natural forms: today, tomorrow 9:00, fri, +3d, in 2 weeks. null clears"
    ))
}

fn priority() -> Value {
    json!({ "type": "string", "enum": ["none", "low", "medium", "high", "urgent"] })
}

fn string_list(desc: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": desc })
}

fn object(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn filter_props() -> Value {
    json!({
        "project": s("Project key or name. Defaults to the current repository's project; \"*\" = all projects"),
        "status": string_list("Status names (any of)"),
        "category": { "type": "array", "items": { "type": "string", "enum": ["todo", "in_progress", "done", "cancelled"] }, "description": "Status categories (any of). Closed tasks are hidden unless requested" },
        "min_priority": priority(),
        "tags": string_list("Tasks must have all of these tags"),
        "assignee": s("me, agent:<name>, agent:* (any agent) or none"),
        "claimed_by": s("agent:<name>, any or none"),
        "due_before": date("Due on or before"),
        "due_after": date("Due on or after"),
        "search": s("Case-insensitive text search in title, description and reference"),
        "parent": s("Only subtasks of this task reference"),
        "top_level": { "type": "boolean", "description": "Only tasks without a parent" },
        "include_closed": { "type": "boolean", "description": "Include done and cancelled tasks" },
        "sort": { "type": "string", "enum": ["manual", "priority", "due", "created", "updated", "title"] },
        "limit": { "type": "integer", "minimum": 1 }
    })
}

fn task_props() -> Value {
    json!({
        "description": s("Markdown description"),
        "project": s("Project key or name (defaults to the current repository's project, else Inbox)"),
        "status": s("Status name, e.g. Todo, In Progress, Review, Done"),
        "priority": priority(),
        "parent": s("Parent task reference — makes this a subtask"),
        "due": date("Due date"),
        "scheduled_start": date("Start of a calendar time block"),
        "scheduled_end": date("End of the calendar time block"),
        "estimate_min": { "type": "integer", "description": "Estimate in minutes" },
        "assignee": s("me, agent:<name>, agent:* (any agent) or null"),
        "recurrence": s("daily, weekdays, every monday, every 2 weeks, or an RRULE like FREQ=MONTHLY;BYMONTHDAY=1"),
        "tags": string_list("Tags (without #)"),
        "links": string_list("Related URLs, file paths, branches or PRs"),
        "fields": { "type": "object", "description": "Custom field values by field name" }
    })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(ao), Value::Object(bo)) = (a.as_object_mut(), b) {
        ao.extend(bo);
    }
    a
}

fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "get_context",
            method: "get_context",
            title: "Project context",
            description: "Snapshot of the project: counts per status, tasks in progress, overdue tasks, next up, the agent queue and recent activity. Call this first to orient yourself.",
            schema: || object(json!({ "project": s("Project key; defaults to the current repository's project, \"*\" = all") }), &[]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "list_projects",
            method: "list_projects",
            title: "List projects",
            description: "List projects with their keys, linked repository paths and open task counts.",
            schema: || object(json!({ "include_archived": { "type": "boolean" } }), &[]),
            read_only: true,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "list_tasks",
            method: "list_tasks",
            title: "List tasks",
            description: "Query tasks with filters. Returns open tasks of the current project by default.",
            schema: || object(filter_props(), &[]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "get_task",
            method: "get_task",
            title: "Get task",
            description: "Full task details including description, subtasks, comments, reminders and change history.",
            schema: || object(json!({ "ref": task_ref() }), &["ref"]),
            read_only: true,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "create_task",
            method: "create_task",
            title: "Create task",
            description: "Create a task. Use `parent` for subtasks and `assignee: \"agent:*\"` to queue work for agents.",
            schema: || object(merge(json!({ "title": s("Short imperative title") }), task_props()), &["title"]),
            read_only: false,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "quick_add",
            method: "quick_add",
            title: "Quick add",
            description: "Create a task from one line of quick-add syntax: `Fix login #auth !high @tomorrow_9:00 ^WEB ~weekly >me`. Tokens: #tag, !priority, @due (use _ for spaces), ^PROJECT, ~recurrence, >assignee.",
            schema: || object(json!({ "text": s("Quick-add text"), "project": s("Project key (if not given via ^KEY)") }), &["text"]),
            read_only: false,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "update_task",
            method: "update_task",
            title: "Update task",
            description: "Change task fields. Only given fields change; null clears a field. Use add_tags/remove_tags for incremental tag edits and `status` to move it through the workflow.",
            schema: || {
                object(
                    merge(
                        merge(json!({ "ref": task_ref(), "title": s("New title") }), task_props()),
                        json!({
                            "add_tags": string_list("Tags to add"),
                            "remove_tags": string_list("Tags to remove"),
                            "add_links": string_list("Links to add"),
                            "project": s("Move the task (and its subtasks) to this project")
                        }),
                    ),
                    &["ref"],
                )
            },
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "complete_task",
            method: "complete_task",
            title: "Complete task",
            description: "Mark a task done. For recurring tasks the next occurrence is created and returned as `next`.",
            schema: || object(json!({ "ref": task_ref() }), &["ref"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "reopen_task",
            method: "reopen_task",
            title: "Reopen task",
            description: "Move a done/cancelled task back to todo.",
            schema: || object(json!({ "ref": task_ref() }), &["ref"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "delete_task",
            method: "delete_task",
            title: "Delete task",
            description: "Permanently delete a task and its subtasks. Usually not permitted for agents; prefer completing or cancelling (status \"Cancelled\").",
            schema: || object(json!({ "ref": task_ref() }), &["ref"]),
            read_only: false,
            destructive: true,
            default_project: false,
        },
        Tool {
            name: "add_comment",
            method: "add_comment",
            title: "Comment on task",
            description: "Add a markdown comment to a task. Use it to report progress, findings, blockers or a summary of what you did.",
            schema: || object(json!({ "ref": task_ref(), "body": s("Markdown comment") }), &["ref", "body"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "schedule_task",
            method: "schedule_task",
            title: "Schedule task",
            description: "Plan a task: set a due date, a calendar time block (start + end or duration_min), a reminder and/or a recurrence. Pass null to clear a value.",
            schema: || {
                object(
                    json!({
                        "ref": task_ref(),
                        "due": date("Due date"),
                        "start": date("Time block start"),
                        "end": date("Time block end"),
                        "duration_min": { "type": "integer", "description": "Block length in minutes (with start)" },
                        "remind": date("When to send a desktop reminder"),
                        "recurrence": s("daily, weekdays, every monday, every 2 weeks, FREQ=... (null clears)")
                    }),
                    &["ref"],
                )
            },
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "get_agenda",
            method: "agenda",
            title: "Agenda",
            description: "Open tasks due or scheduled in the next days, grouped by day, with overdue tasks first.",
            schema: || object(json!({ "days": { "type": "integer", "default": 7 }, "from": s("Start date (default today)"), "project": s("Project key; \"*\" = all") }), &[]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "agent_queue",
            method: "agent_queue",
            title: "Agent queue",
            description: "Unclaimed open tasks assigned to you or to any agent, best first.",
            schema: || object(json!({ "project": s("Project key; \"*\" = all"), "tags": string_list("Required tags"), "include_unassigned": { "type": "boolean", "description": "Also include unassigned tasks" }, "limit": { "type": "integer" } }), &[]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "claim_next_task",
            method: "claim_next",
            title: "Claim next task",
            description: "Claim the best task from the agent queue: it becomes In Progress and owned by you. Returns null when the queue is empty. Release it if you cannot finish.",
            schema: || object(json!({ "project": s("Project key; \"*\" = all"), "tags": string_list("Required tags"), "include_unassigned": { "type": "boolean" } }), &[]),
            read_only: false,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "claim_task",
            method: "claim_task",
            title: "Claim task",
            description: "Claim a specific task so other agents don't work on it.",
            schema: || object(json!({ "ref": task_ref() }), &["ref"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "release_task",
            method: "release_task",
            title: "Release task",
            description: "Give up a claim. The task returns to todo unless keep_status is true.",
            schema: || object(json!({ "ref": task_ref(), "keep_status": { "type": "boolean" } }), &["ref"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "list_statuses",
            method: "list_statuses",
            title: "List statuses",
            description: "Workflow statuses available in a project and their categories.",
            schema: || object(json!({ "project": s("Project key") }), &[]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "list_tags",
            method: "list_tags",
            title: "List tags",
            description: "All tags with their open task counts.",
            schema: || object(json!({}), &[]),
            read_only: true,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "list_fields",
            method: "list_fields",
            title: "List custom fields",
            description: "Custom field definitions (name, kind, options) usable in `fields`.",
            schema: || object(json!({ "project": s("Project key") }), &[]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "list_activity",
            method: "list_events",
            title: "Activity log",
            description: "Recent changes (newest first) with actor and summary.",
            schema: || object(json!({ "since": date("Only events since"), "actor": s("user, agents or agent:<name>"), "limit": { "type": "integer", "default": 100 } }), &[]),
            read_only: true,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "create_project",
            method: "create_project",
            title: "Create project",
            description: "Create a project, optionally linked to a repository path.",
            schema: || object(json!({ "name": s("Project name"), "key": s("Short uppercase key (derived if omitted)"), "description": s("Description"), "repo_path": s("Absolute repository path") }), &["name"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
    ]
}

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
    fn tool_schemas_are_objects() {
        for tool in tools() {
            let schema = (tool.schema)();
            assert_eq!(schema["type"], "object", "{}", tool.name);
            assert!(
                tudoli_core::api::METHODS.contains(&tool.method),
                "{}",
                tool.method
            );
        }
    }

    #[test]
    fn sanitizes_client_names() {
        assert_eq!(sanitize_agent_name("Claude Code"), "claude-code");
        assert_eq!(sanitize_agent_name("cursor-vscode"), "cursor-vscode");
        assert_eq!(sanitize_agent_name("!!!"), "mcp-client");
    }
}
