//! Usage instructions for AI agents (printed by `tudoli instructions`, sent as MCP
//! `instructions`, and mirrored in docs/AGENTS.md).

pub fn text(project: Option<&str>) -> String {
    let scope = match project {
        Some(p) => format!(
            "This repository is linked to the Tudoli project `{p}`; commands default to it.\n"
        ),
        None => "Run `tudoli init` in a git repository to link it to a project.\n".to_string(),
    };
    format!(
        r#"## Task management with Tudoli

This project tracks work in Tudoli. {scope}
Always identify yourself and request JSON:

    export TUDOLI_AGENT=<your-name>   # e.g. claude, codex, cursor
    export TUDOLI_OUTPUT=json

Orient yourself:

    tudoli context                    # in progress, overdue, next up, agent queue
    tudoli list [--tag x] [--today]   # open tasks; -a includes done, -A all projects
    tudoli show WEB-12                # details, subtasks, comments, history

Pick up work from the agent queue:

    tudoli next --claim               # claim the best task assigned to agents
    tudoli claim WEB-12 / tudoli release WEB-12

Autonomy: the user decides how much you may do alone. If a command answers `pending_review`
or `review_requested`, do not retry — your work waits for the user's approval
(`tudoli review list --actor agent:<you> -a` shows decisions and rejection notes; fix and finish again).

Report and finish:

    tudoli comment WEB-12 "What I did / found / am blocked on"
    tudoli edit WEB-12 --status Review --tag +needs-review
    tudoli done WEB-12

Game assets reviewed in Proofroom: put this task's key on the Proofroom task
(`create_task` with `external_ref: "WEB-12"`, `link_external`, or `proof create --ref WEB-12`).
Review results then come back to Tudoli by themselves — a returned version reappears in your queue
with the reviewer's comments; don't mark such a task done yourself before it is approved.

Create and plan:

    tudoli plan "Goal" -s "Step one" -s "Step two <- 1"   # steps with dependencies, atomic
    tudoli dep add KEY-3 KEY-2                           # KEY-3 waits for KEY-2

    tudoli add "Fix flaky test #ci !high @tomorrow"     # quick-add syntax
    tudoli add "Write migration" --parent WEB-12        # subtask
    tudoli schedule WEB-12 --start "fri 14:00" --duration 90 --remind "fri 13:45"
    tudoli add "Rotate keys ~every_month" --assign me

Quick-add tokens: #tag  !low|medium|high|urgent  @due (use _ for spaces)  ^PROJECT  ~recurrence  >assignee
Exit codes: 0 ok, 2 not found, 3 permission denied, 4 invalid input, 5 conflict.
Permissions are set by the user in the Tudoli app; deleting is usually not allowed — cancel instead
(`tudoli edit WEB-12 --status Cancelled`).
"#
    )
}

pub fn mcp(project: Option<&str>, actor: &str) -> String {
    let scope = match project {
        Some(p) => format!("The current repository is linked to project {p}; tools default to it (pass project \"*\" for all projects)."),
        None => "No project is linked to the current directory; tasks without a project go to the Inbox.".to_string(),
    };
    format!(
        "Tudoli is the user's task list. You act as {actor}; your changes are attributed to you and shown in the user's app. {scope} \
Start with get_context. When working from the agent queue: claim_next_task, report progress with add_comment, then complete_task \
(or release_task if you stop). Reference tasks by their key like WEB-12. Dates accept natural forms (tomorrow 9:00, fri, +3d). \
Prefer status \"Cancelled\" over delete_task. \
When a task's game assets go to Proofroom for review, pass the task key (e.g. WEB-12) as external_ref there: review results then update the task here."
    )
}
