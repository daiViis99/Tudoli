//! Tool definitions shared by the MCP server and the voice assistant.
//!
//! Every tool maps onto a method of [`crate::api::dispatch`], so agents and voice get exactly
//! the same behaviour (and permission checks) as the CLI and the desktop app.

use serde_json::{json, Value};

/// A tool exposed to agents (MCP) and to the voice assistant (LLM tool calling).
#[derive(Clone)]
pub struct Tool {
    pub name: &'static str,
    pub method: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    pub read_only: bool,
    pub destructive: bool,
    /// Inject the current repository's project when the caller gives none.
    pub default_project: bool,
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
        "blocked": { "type": "boolean", "description": "true = only tasks waiting on unfinished dependencies, false = only tasks that are ready to start" },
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
        "blocked_by": string_list("References of tasks that must be finished before this one can start"),
        "fields": { "type": "object", "description": "Custom field values by field name" }
    })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(ao), Value::Object(bo)) = (a.as_object_mut(), b) {
        ao.extend(bo);
    }
    a
}

pub fn tools() -> Vec<Tool> {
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
                            "add_blocked_by": string_list("Task references this task must wait for"),
                            "remove_blocked_by": string_list("Dependencies to remove"),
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
            name: "get_repo_context",
            method: "get_repo_context",
            title: "Repository context",
            description: "What the project's repository folder contains: branch, recent commits, file tree (secrets excluded), languages and key documents (README, CLAUDE.md, package.json, ...). Use it to understand a project before planning or answering questions about it.",
            schema: || object(json!({ "project": s("Project key; defaults to the current repository's project") }), &[]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "read_repo_file",
            method: "read_repo_file",
            title: "Read repository file",
            description: "Read one text file (up to 64 KB) from the project's repository folder. Secrets (.env, keys), binaries and anything outside the folder are refused.",
            schema: || object(json!({ "project": s("Project key; defaults to the current repository's project"), "path": s("Path relative to the repository root, e.g. src/main.rs") }), &["path"]),
            read_only: true,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "create_plan",
            method: "create_plan",
            title: "Create plan",
            description: "Break a goal into steps with dependencies, atomically. Creates a goal task with one subtask per step; `depends_on` lists zero-based indexes of steps that must finish first. Agents only receive unblocked steps from the queue, so order matters. Use `assignee: \"agent:*\"` to queue the steps for agents.",
            schema: || {
                object(
                    json!({
                        "goal": s("The overall goal (becomes the parent task). Not needed when `parent` is given"),
                        "parent": s("Plan INTO this existing task: the steps become its subtasks and no new goal is created"),
                        "description": s("Context for the goal (markdown)"),
                        "project": s("Project key (defaults to the current repository's project)"),
                        "priority": priority(),
                        "due": date("Due date of the goal"),
                        "tags": string_list("Tags for the goal"),
                        "assignee": s("Default assignee for the steps, e.g. agent:* or me"),
                        "steps": {
                            "type": "array",
                            "minItems": 1,
                            "description": "Ordered steps. Keep each step small enough for one agent session.",
                            "items": object(json!({
                                "title": s("Short imperative title"),
                                "description": s("What to do and how to know it is done"),
                                "depends_on": { "type": "array", "items": { "type": "integer", "minimum": 0 }, "description": "Indexes of steps that must be finished first" },
                                "priority": priority(),
                                "estimate_min": { "type": "integer" },
                                "assignee": s("Overrides the default assignee"),
                                "tags": string_list("Tags"),
                                "due": date("Due date")
                            }), &["title"])
                        }
                    }),
                    &["steps"],
                )
            },
            read_only: false,
            destructive: false,
            default_project: true,
        },
        Tool {
            name: "add_dependency",
            method: "add_dependency",
            title: "Add dependency",
            description: "Make a task wait for another one. Cycles are rejected. The task is excluded from the agent queue until the blocker is done or cancelled.",
            schema: || object(json!({ "ref": task_ref(), "blocked_by": task_ref() }), &["ref", "blocked_by"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "remove_dependency",
            method: "remove_dependency",
            title: "Remove dependency",
            description: "Stop a task from waiting for another one.",
            schema: || object(json!({ "ref": task_ref(), "blocked_by": task_ref() }), &["ref", "blocked_by"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "list_proposals",
            method: "list_proposals",
            title: "My proposals and reviews",
            description: "Your proposals and review requests with their status. If the user rejected something, `note` explains why — read it and fix the work. When your autonomy is `suggest`, changes you make are stored as proposals until the user approves them; when it is `review`, finishing a task only requests a review.",
            schema: || object(json!({ "status": { "type": "string", "enum": ["pending", "approved", "rejected"] }, "limit": { "type": "integer" } }), &[]),
            read_only: true,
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
            name: "plan_day",
            method: "plan_day",
            title: "Plan the day",
            description: "Propose a schedule for a day: time blocks for overdue, due and in-progress tasks around fixed commitments, plus habits still due and what did not fit. Changes nothing — show it, then call apply_day_plan with the blocks the user accepts.",
            schema: || object(json!({ "date": s("YYYY-MM-DD, today (default) or tomorrow"), "start": s("Working day start HH:MM (default from settings, 09:00)"), "end": s("Working day end HH:MM (default 18:00)") }), &[]),
            read_only: true,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "apply_day_plan",
            method: "apply_day_plan",
            title: "Apply day plan",
            description: "Put the accepted time blocks from plan_day on the calendar, and optionally push other tasks to another day (`defer`, `defer_to`). Atomic.",
            schema: || object(json!({
                "blocks": { "type": "array", "items": { "type": "object", "properties": { "ref": s("Task reference"), "start": s("ISO start time"), "end": s("ISO end time") }, "required": ["ref", "start", "end"] } },
                "defer": { "type": "array", "items": { "type": "string" }, "description": "Task references to move to another day" },
                "defer_to": s("tomorrow (default), a weekday or a date")
            }), &[]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "list_habits",
            method: "list_habits",
            title: "List habits",
            description: "Habits and routines with today's status, current streak, this week's count and the last 14 days. `due_today` means still to do today.",
            schema: || object(json!({ "include_archived": { "type": "boolean" } }), &[]),
            read_only: true,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "create_habit",
            method: "create_habit",
            title: "Create habit",
            description: "Start tracking a habit or routine. Daily by default; pass `days` (mon..sun) for specific weekdays or `target` for N times a week.",
            schema: || object(json!({
                "name": s("Habit, e.g. Run, Read 20 pages, Take vitamins"),
                "days": { "type": "array", "items": { "type": "string" }, "description": "Weekdays mon..sun" },
                "target": { "type": "integer", "description": "Times per week (1-7) instead of fixed days" },
                "project": s("Project key (optional)")
            }), &["name"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "check_habit",
            method: "check_habit",
            title: "Check habit",
            description: "Mark a habit done for a day (default today). Find ids with list_habits.",
            schema: || object(json!({ "id": { "type": "integer", "description": "Habit id" }, "day": date("Day, YYYY-MM-DD, today or yesterday"), "note": s("Optional note") }), &["id"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "uncheck_habit",
            method: "uncheck_habit",
            title: "Uncheck habit",
            description: "Undo a habit check-in for a day (default today).",
            schema: || object(json!({ "id": { "type": "integer", "description": "Habit id" }, "day": date("Day, YYYY-MM-DD, today or yesterday") }), &["id"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
        Tool {
            name: "create_project",
            method: "create_project",
            title: "Create project",
            description: "Create a project, optionally linked to a repository path.",
            schema: || object(json!({ "name": s("Project name"), "key": s("Short uppercase key (derived if omitted)"), "description": s("Description"), "repo_path": s("Absolute repository path"), "template": s("Template id: personal, home, health, finance, travel, learning, shopping (adds fitting statuses, fields and starter tasks); omit for a code project") }), &["name"]),
            read_only: false,
            destructive: false,
            default_project: false,
        },
    ]
}

impl Tool {
    /// OpenAI-style function definition (for chat-completions tool calling).
    pub fn to_openai_function(&self) -> Value {
        json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": (self.schema)(),
            }
        })
    }
}

pub fn find_tool(name: &str) -> Option<Tool> {
    tools().into_iter().find(|t| t.name == name)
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
                crate::api::METHODS.contains(&tool.method),
                "{}",
                tool.method
            );
        }
    }

    #[test]
    fn openai_function_shape() {
        let f = find_tool("create_task").unwrap().to_openai_function();
        assert_eq!(f["type"], "function");
        assert_eq!(f["function"]["name"], "create_task");
    }
}
