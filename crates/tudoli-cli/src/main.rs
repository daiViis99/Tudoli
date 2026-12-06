//! `tudoli` — the command line and MCP interface to Tudoli.
//!
//! Humans get readable output; agents pass `--json` (or set `TUDOLI_OUTPUT=json`) and identify
//! themselves with `--agent <name>` / `TUDOLI_AGENT` so their changes are attributed and
//! checked against the permissions configured in the app.

mod instructions;
mod mcp;
mod output;
mod serve;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use serde_json::{json, Value};
use tudoli_core::*;

#[derive(Parser)]
#[command(
    name = "tudoli",
    version,
    about = "Tudoli — a to-do list for developers and their AI agents",
    after_help = "Task references look like WEB-12 (project key + number). Dates accept: today, tomorrow 9:00, fri, +3d, in 2 weeks, 2026-10-12 14:30.\nRun `tudoli instructions` for an agent-oriented usage guide."
)]
struct Cli {
    /// Print machine-readable JSON (recommended for agents)
    #[arg(long, global = true, env = "TUDOLI_JSON")]
    json: bool,

    /// Act as this agent (attributes changes and applies its permissions)
    #[arg(long, global = true, env = "TUDOLI_AGENT")]
    agent: Option<String>,

    /// Database file (default: platform data dir)
    #[arg(long, global = true, env = "TUDOLI_DB")]
    db: Option<PathBuf>,

    /// Default project key (otherwise detected from the current git repository)
    #[arg(long, short = 'P', global = true, env = "TUDOLI_PROJECT")]
    project: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Link the current git repository to a Tudoli project
    Init {
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        key: Option<String>,
        /// Repository path (default: git root of the current directory)
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Manage projects
    #[command(subcommand)]
    Project(ProjectCmd),
    /// List tasks (defaults to the current repository's project)
    #[command(visible_alias = "ls")]
    List(ListArgs),
    /// Show a task with subtasks, comments and history
    Show { task: String },
    /// Add a task. Supports quick-add syntax: "Fix bug #tag !high @tomorrow ^KEY ~weekly >agent"
    Add(AddArgs),
    /// Edit a task
    #[command(visible_alias = "update")]
    Edit(EditArgs),
    /// Mark tasks as done (recurring tasks spawn their next occurrence)
    Done { tasks: Vec<String> },
    /// Reopen a closed task
    Reopen { task: String },
    /// Delete tasks
    #[command(visible_alias = "rm")]
    Delete { tasks: Vec<String> },
    /// Comment on a task (agents: report progress here)
    Comment {
        task: String,
        #[arg(required = true, num_args = 1..)]
        text: Vec<String>,
    },
    /// Set due date, calendar time block, reminder or recurrence
    Schedule(ScheduleArgs),
    /// Tasks due or scheduled in the coming days
    Agenda {
        #[arg(long, default_value_t = 7)]
        days: i64,
        #[arg(long)]
        from: Option<String>,
        /// Include all projects
        #[arg(long, short = 'A')]
        all_projects: bool,
    },
    /// Tasks waiting for agents
    Queue(QueueArgs),
    /// Show (and with --claim, take) the best next task from the agent queue
    Next {
        #[arg(long)]
        claim: bool,
        #[command(flatten)]
        queue: QueueArgs,
    },
    /// Claim a task (marks it in progress and owned by you)
    Claim { task: String },
    /// Release a claimed task
    Release {
        task: String,
        /// Keep the current status instead of moving back to todo
        #[arg(long)]
        keep_status: bool,
    },
    /// Compact project snapshot — a good first call for agents
    Context {
        #[arg(long, short = 'A')]
        all_projects: bool,
    },
    /// Activity log (who changed what)
    Log {
        #[arg(long)]
        since: Option<String>,
        /// `user`, `agents` or `agent:<name>`
        #[arg(long)]
        actor: Option<String>,
        #[arg(long)]
        task: Option<String>,
        #[arg(long, short = 'n', default_value_t = 30)]
        limit: i64,
    },
    /// List tags
    Tags,
    /// List workflow statuses
    Statuses,
    /// Manage custom fields
    #[command(subcommand)]
    Field(FieldCmd),
    /// Run an agent on a task in an isolated git worktree (streams its output)
    Dispatch(DispatchArgs),
    /// Agent runs started with `dispatch` (or from the app)
    #[command(subcommand)]
    Runs(RunsCmd),
    /// Review inbox: what agents proposed or finished (user only for approve/reject)
    #[command(subcommand)]
    Review(ReviewCmd),
    /// Manage task dependencies (what blocks what)
    #[command(subcommand)]
    Dep(DepCmd),
    /// Plan a day: propose time blocks around what is already scheduled
    Day(DayArgs),
    /// Habits and routines: list, add, check in
    #[command(subcommand)]
    Habit(HabitCmd),
    /// Break a goal into dependent steps (atomic). Steps: -s "Title" or -s "Title <- 1,2"
    Plan(PlanArgs),
    /// Manage agent permissions
    #[command(subcommand)]
    Agent(AgentCmd),
    /// Proofroom (game asset review) sync: review results update the linked tasks
    #[command(subcommand)]
    Proofroom(ProofroomCmd),
    /// Run the MCP server on stdio (for Claude Code, Claude Desktop, Cursor, ...)
    Mcp,
    /// Local HTTP bridge for UI development (127.0.0.1 only)
    Serve {
        #[arg(long, default_value_t = 7878)]
        port: u16,
    },
    /// Call any core API method with JSON params (see `tudoli api --list`)
    Api {
        method: Option<String>,
        /// JSON object with parameters
        params: Option<String>,
        #[arg(long)]
        list: bool,
    },
    /// Print usage instructions for AI agents (paste into CLAUDE.md / AGENTS.md)
    #[command(visible_alias = "agent-instructions")]
    Instructions,
    /// Export the whole database as JSON
    Export,
}

#[derive(Subcommand)]
enum ProofroomCmd {
    /// Show the configuration and the last sync
    Status,
    /// Set the Proofroom address and turn background sync on (`--off` to turn it off)
    Url {
        url: String,
        #[arg(long)]
        off: bool,
    },
    /// Save a Proofroom agent token in the system keychain (read from stdin)
    Login,
    /// Remove the saved token
    Logout,
    /// Check the address and the token
    Test,
    /// Fetch review results now
    Sync,
}

#[derive(Subcommand)]
enum ProjectCmd {
    /// List projects
    #[command(visible_alias = "ls")]
    List {
        #[arg(long)]
        archived: bool,
    },
    /// Create a project
    Add {
        name: String,
        #[arg(long)]
        key: Option<String>,
        #[arg(long)]
        repo: Option<PathBuf>,
        #[arg(long)]
        color: Option<String>,
        #[arg(long, short = 'd')]
        description: Option<String>,
        /// Start from a template (see `tudoli project templates`): personal, home, health, …
        #[arg(long, short = 't')]
        template: Option<String>,
    },
    /// List the project templates
    Templates,
    /// Show a project
    Show { project: String },
    /// Edit a project
    Edit {
        project: String,
        #[arg(long)]
        name: Option<String>,
        /// Repository path (`none` to unlink)
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        color: Option<String>,
        #[arg(long, short = 'd')]
        description: Option<String>,
    },
    /// Archive a project
    Archive { project: String },
    /// Unarchive a project
    Unarchive { project: String },
    /// Delete a project and all of its tasks
    #[command(visible_alias = "rm")]
    Delete {
        project: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum FieldCmd {
    /// List custom fields
    #[command(visible_alias = "ls")]
    List,
    /// Create a custom field
    Add {
        name: String,
        #[arg(long, value_enum)]
        kind: FieldKindArg,
        /// Options for select fields (comma separated)
        #[arg(long, value_delimiter = ',')]
        options: Vec<String>,
        /// Only for this project (default: global)
        #[arg(long)]
        only_project: Option<String>,
    },
    /// Delete a custom field
    #[command(visible_alias = "rm")]
    Delete { id: i64 },
}

#[derive(Clone, Copy, ValueEnum)]
enum FieldKindArg {
    Text,
    Number,
    Select,
    Date,
    Bool,
    Url,
}

#[derive(Subcommand)]
enum AgentCmd {
    /// List agents and their permissions
    #[command(visible_alias = "ls")]
    List,
    /// Grant capabilities (read, create, update, delete, schedule, claim, comment, all)
    Allow {
        name: String,
        #[arg(required = true)]
        capabilities: Vec<String>,
    },
    /// Revoke capabilities
    Deny {
        name: String,
        #[arg(required = true)]
        capabilities: Vec<String>,
    },
    /// Restrict an agent to project keys (`all` removes the restriction)
    Scope {
        name: String,
        #[arg(required = true)]
        projects: Vec<String>,
    },
    /// How much an agent may do alone: suggest | review | autonomous
    Autonomy { name: String, level: String },
    /// Reset an agent to the default policy
    Reset { name: String },
    /// Show or change the default policy for agents without their own
    Default {
        #[arg(long, value_delimiter = ',')]
        allow: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        deny: Vec<String>,
        /// Default autonomy for agents without their own policy
        #[arg(long)]
        autonomy: Option<String>,
    },
    /// Forget an agent
    #[command(visible_alias = "rm")]
    Remove { name: String },
}

#[derive(Args)]
struct DispatchArgs {
    /// Task to work on
    task: String,
    /// Agent to run (identity, permissions and default command come from it)
    #[arg(long = "with", default_value = "claude")]
    with: String,
    /// Work directly in the repository instead of an isolated worktree
    #[arg(long)]
    no_worktree: bool,
    /// Command template instead of the configured one, e.g. "claude -p" or "myagent {prompt_file}"
    #[arg(long)]
    command: Option<String>,
}

#[derive(Subcommand)]
enum RunsCmd {
    /// List runs (newest first, running ones on top)
    #[command(visible_alias = "ls")]
    List {
        /// Only runs for this task
        #[arg(long)]
        task: Option<String>,
        #[arg(long, short = 'n', default_value_t = 20)]
        limit: i64,
    },
    /// Show one run
    Show { id: i64 },
    /// Print the end of a run's log
    Log {
        id: i64,
        #[arg(long, short = 'n', default_value_t = 100)]
        lines: usize,
    },
    /// Stop a running agent and its child processes
    Cancel {
        id: i64,
        /// Kill immediately (SIGKILL) instead of asking nicely
        #[arg(long)]
        force: bool,
    },
    /// Check that an agent's command can be started
    Test {
        agent: String,
        #[arg(long)]
        command: Option<String>,
    },
}

#[derive(Subcommand)]
enum ReviewCmd {
    /// List proposals and review requests (pending by default)
    #[command(visible_alias = "ls")]
    List {
        /// Include approved and rejected ones
        #[arg(long, short = 'a')]
        all: bool,
        /// `agents` or `agent:<name>`
        #[arg(long)]
        actor: Option<String>,
    },
    /// Approve (applies a proposal / completes the task)
    Approve {
        /// Proposal ids, or `all`
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Reject with an optional note the agent can read
    Reject {
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long, short = 'm')]
        note: Option<String>,
    },
}

#[derive(Subcommand)]
enum DepCmd {
    /// `TASK` waits for `BLOCKER`
    Add { task: String, blocker: String },
    /// `TASK` no longer waits for `BLOCKER`
    #[command(visible_alias = "rm")]
    Remove { task: String, blocker: String },
}

#[derive(Args)]
struct DayArgs {
    /// today (default), tomorrow or YYYY-MM-DD
    date: Option<String>,
    /// Working day start (HH:MM)
    #[arg(long)]
    start: Option<String>,
    /// Working day end (HH:MM)
    #[arg(long)]
    end: Option<String>,
    /// Put the proposed blocks on the calendar
    #[arg(long)]
    apply: bool,
    /// With --apply: move the tasks that did not fit to tomorrow
    #[arg(long, requires = "apply")]
    defer_rest: bool,
}

#[derive(Subcommand)]
enum HabitCmd {
    /// Habits with today's status and streaks
    #[command(visible_alias = "ls")]
    List {
        /// Include archived habits
        #[arg(long)]
        all: bool,
    },
    /// Start tracking a habit (daily unless --days or --times is given)
    Add {
        name: String,
        /// Only on these weekdays, e.g. mon,wed,fri
        #[arg(long, value_delimiter = ',')]
        days: Vec<String>,
        /// This many times a week, on any day
        #[arg(long)]
        times: Option<i64>,
        #[arg(long, short = 'P')]
        project: Option<String>,
    },
    /// Mark a habit done (id or part of its name)
    Check {
        habit: String,
        /// today (default), yesterday or YYYY-MM-DD
        #[arg(long)]
        day: Option<String>,
        #[arg(long)]
        note: Option<String>,
    },
    /// Undo a check-in
    Uncheck {
        habit: String,
        #[arg(long)]
        day: Option<String>,
    },
    /// Stop tracking and delete a habit with its history
    #[command(visible_alias = "rm")]
    Remove { habit: String },
}

#[derive(Args)]
struct PlanArgs {
    /// The goal (becomes the parent task)
    goal: Option<String>,
    /// Step title; append ` <- 1,2` to depend on steps 1 and 2 (1-based). Repeatable.
    #[arg(long = "step", short = 's')]
    steps: Vec<String>,
    /// Read the whole plan as JSON from a file (`-` = stdin); see `create_plan` in docs/AGENTS.md
    #[arg(long, value_name = "FILE")]
    file: Option<String>,
    #[arg(long, short = 'd')]
    description: Option<String>,
    #[arg(long, short = 'p')]
    priority: Option<String>,
    #[arg(long)]
    due: Option<String>,
    #[arg(long, short = 't')]
    tag: Vec<String>,
    /// Default assignee of the steps (`agent` queues them for agents)
    #[arg(long)]
    assign: Option<String>,
    /// Plan into this existing task (its steps become subtasks) instead of creating a goal
    #[arg(long, value_name = "TASK")]
    into: Option<String>,
    /// Let this agent explore the repository and make the plan (runs it in the foreground)
    #[arg(long, value_name = "AGENT", conflicts_with_all = ["into", "file", "steps"])]
    with: Option<String>,
    /// Override the agent command template (with `--with`)
    #[arg(long, requires = "with")]
    command: Option<String>,
}

#[derive(Args)]
struct ListArgs {
    /// Only blocked tasks
    #[arg(long, conflicts_with = "ready")]
    blocked: bool,
    /// Only tasks that are ready to start (not blocked)
    #[arg(long)]
    ready: bool,
    /// Status name(s)
    #[arg(long, short = 's', value_delimiter = ',')]
    status: Vec<String>,
    /// Status category: todo, in_progress, done, cancelled
    #[arg(long, short = 'c', value_delimiter = ',')]
    category: Vec<String>,
    #[arg(long, short = 'p', value_delimiter = ',')]
    priority: Vec<String>,
    #[arg(long)]
    min_priority: Option<String>,
    /// Required tag(s)
    #[arg(long, short = 't')]
    tag: Vec<String>,
    /// me, agent:<name>, agent:* or none
    #[arg(long)]
    assignee: Option<String>,
    /// agent:<name>, any or none
    #[arg(long)]
    claimed_by: Option<String>,
    #[arg(long)]
    due_before: Option<String>,
    #[arg(long)]
    due_after: Option<String>,
    /// Due today or overdue
    #[arg(long)]
    today: bool,
    /// Overdue only
    #[arg(long)]
    overdue: bool,
    /// Text search in title, description and reference
    #[arg(long, short = 'q')]
    search: Option<String>,
    /// Subtasks of a task
    #[arg(long)]
    parent: Option<String>,
    /// Include done and cancelled tasks
    #[arg(long, short = 'a')]
    all: bool,
    /// List across all projects
    #[arg(long, short = 'A')]
    all_projects: bool,
    /// Flat list instead of a subtask tree
    #[arg(long)]
    flat: bool,
    #[arg(long, value_enum, default_value_t = SortArg::Manual)]
    sort: SortArg,
    #[arg(long, short = 'n')]
    limit: Option<i64>,
}

#[derive(Clone, Copy, ValueEnum)]
enum SortArg {
    Manual,
    Priority,
    Due,
    Created,
    Updated,
    Title,
}

#[derive(Args)]
struct AddArgs {
    /// Task(s) that must be finished first
    #[arg(long = "blocked-by")]
    blocked_by: Vec<String>,
    /// Title (with optional quick-add tokens)
    #[arg(required = true, num_args = 1..)]
    text: Vec<String>,
    #[arg(long, short = 'd')]
    description: Option<String>,
    #[arg(long, short = 'p')]
    priority: Option<String>,
    #[arg(long)]
    due: Option<String>,
    #[arg(long, short = 't')]
    tag: Vec<String>,
    #[arg(long)]
    status: Option<String>,
    /// Parent task (creates a subtask)
    #[arg(long)]
    parent: Option<String>,
    /// me, <agent-name>, agent (any agent)
    #[arg(long)]
    assign: Option<String>,
    /// daily, weekdays, every monday, every 2 weeks, FREQ=...
    #[arg(long)]
    repeat: Option<String>,
    #[arg(long)]
    remind: Vec<String>,
    /// Calendar block start
    #[arg(long)]
    start: Option<String>,
    #[arg(long)]
    end: Option<String>,
    /// Estimate in minutes
    #[arg(long)]
    estimate: Option<i64>,
    #[arg(long)]
    link: Vec<String>,
    /// Custom field value: name=value
    #[arg(long, value_parser = parse_kv)]
    field: Vec<(String, String)>,
    /// Do not interpret quick-add tokens in the title
    #[arg(long)]
    raw: bool,
}

#[derive(Args)]
struct EditArgs {
    task: String,
    /// Add a dependency on this task
    #[arg(long = "blocked-by")]
    blocked_by: Vec<String>,
    /// Remove the dependency on this task
    #[arg(long)]
    unblock: Vec<String>,
    #[arg(long)]
    title: Option<String>,
    #[arg(long, short = 'd')]
    description: Option<String>,
    /// Append a paragraph to the description
    #[arg(long)]
    append: Option<String>,
    #[arg(long, short = 's')]
    status: Option<String>,
    #[arg(long, short = 'p')]
    priority: Option<String>,
    /// Due date (`none` clears)
    #[arg(long)]
    due: Option<String>,
    /// `+tag` adds, `-tag` removes, `tag` adds
    #[arg(long, short = 't', allow_hyphen_values = true)]
    tag: Vec<String>,
    /// Assignee (`none` clears)
    #[arg(long)]
    assign: Option<String>,
    /// Parent task (`none` clears)
    #[arg(long)]
    parent: Option<String>,
    /// Move to project
    #[arg(long = "to-project")]
    to_project: Option<String>,
    /// Recurrence (`none` clears)
    #[arg(long)]
    repeat: Option<String>,
    /// Estimate in minutes (`0` clears)
    #[arg(long)]
    estimate: Option<i64>,
    #[arg(long)]
    link: Vec<String>,
    #[arg(long, value_parser = parse_kv)]
    field: Vec<(String, String)>,
}

#[derive(Args)]
struct ScheduleArgs {
    task: String,
    #[arg(long)]
    due: Option<String>,
    /// Calendar block start
    #[arg(long)]
    start: Option<String>,
    #[arg(long)]
    end: Option<String>,
    /// Block length in minutes (with --start)
    #[arg(long)]
    duration: Option<i64>,
    #[arg(long)]
    remind: Option<String>,
    #[arg(long)]
    repeat: Option<String>,
    /// Remove due date, time block and recurrence
    #[arg(long)]
    clear: bool,
}

#[derive(Args, Clone)]
struct QueueArgs {
    /// Also consider unassigned tasks
    #[arg(long, short = 'u')]
    unassigned: bool,
    #[arg(long, short = 't')]
    tag: Vec<String>,
    /// Consider all projects
    #[arg(long, short = 'A')]
    all_projects: bool,
    #[arg(long, short = 'n')]
    limit: Option<i64>,
}

fn parse_kv(s: &str) -> Result<(String, String), String> {
    s.split_once('=')
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .ok_or_else(|| format!("expected name=value, got '{s}'"))
}

fn is_none(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "none" | "null" | "clear" | ""
    )
}

fn none_or(s: Option<String>) -> Option<Option<String>> {
    s.map(|v| if is_none(&v) { None } else { Some(v) })
}

struct Ctx {
    t: Tudoli,
    actor: Actor,
    json: bool,
    project: Option<String>,
}

impl Ctx {
    /// Suggest-mode agents don't change anything directly: the call is stored as a proposal.
    /// Returns true when it was intercepted (the pending answer has been printed).
    fn gate(&self, method: &str, params: Value) -> Result<bool> {
        self.gate_many(method, vec![params])
    }

    fn gate_many(&self, method: &str, items: Vec<Value>) -> Result<bool> {
        let mut pending = Vec::new();
        for p in &items {
            if let Some(r) = self.t.gate(&self.actor, method, p)? {
                pending.push(r);
            }
        }
        if pending.is_empty() {
            return Ok(false);
        }
        let show = |r: &Value| {
            println!(
                "⏳ proposal #{} saved: {} — waiting for the user to approve it in Tudoli",
                r["proposal_id"],
                r["summary"].as_str().unwrap_or_default()
            );
        };
        if pending.len() == 1 {
            self.print(&pending[0], show)?;
        } else {
            self.print(&pending, |list| list.iter().for_each(show))?;
        }
        Ok(true)
    }

    fn print<T: Serialize>(&self, value: &T, human: impl FnOnce(&T)) -> Result<()> {
        if self.json {
            println!("{}", serde_json::to_string_pretty(value)?);
        } else {
            human(value);
        }
        Ok(())
    }

    fn project_or(&self, all: bool) -> Option<String> {
        if all {
            None
        } else {
            self.project.clone()
        }
    }
}

fn git_root(start: &std::path::Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|p| p.join(".git").exists())
        .map(|p| p.to_path_buf())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json || std::env::var("TUDOLI_OUTPUT").is_ok_and(|v| v == "json");
    match run(cli, json) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if json {
                println!("{}", json!({ "error": e.to_json() }));
            } else {
                eprintln!("error: {e}");
            }
            ExitCode::from(e.exit_code() as u8)
        }
    }
}

fn run(cli: Cli, json: bool) -> Result<()> {
    let actor = match cli.agent.as_deref().filter(|a| !a.is_empty()) {
        Some(a) => Actor::Agent(a.strip_prefix("agent:").unwrap_or(a).to_string()),
        None => Actor::User,
    };
    if let Actor::Agent(name) = &actor {
        validate_agent_name(name)?;
    }
    let path = cli.db.clone().unwrap_or_else(db::default_db_path);
    let t = Tudoli::open(&path)?;

    // Default project: explicit flag/env, else the project linked to the current git repo.
    let project = match cli.project.clone().filter(|p| !p.is_empty() && p != "*") {
        Some(p) => Some(t.find_project(&p)?.key),
        None => std::env::current_dir()
            .ok()
            .and_then(|cwd| t.project_for_path(&cwd).ok().flatten())
            .map(|p| p.key),
    };

    if let Command::Mcp = cli.command {
        return mcp::run(t, cli.agent, project);
    }
    if let Command::Serve { port } = cli.command {
        return serve::run(t, port);
    }

    let ctx = Ctx {
        t,
        actor,
        json,
        project,
    };
    let t = &ctx.t;
    let actor = &ctx.actor;
    match cli.command {
        Command::Mcp | Command::Serve { .. } => unreachable!(),
        Command::Init { name, key, path } => {
            let cwd = std::env::current_dir()?;
            let repo = match path {
                Some(p) => p,
                None => git_root(&cwd).ok_or_else(|| {
                    Error::validation(
                        "not inside a git repository (use --path to link another directory)",
                    )
                })?,
            };
            if let Some(existing) = t.project_for_path(&repo)? {
                if existing.repo_path.as_deref()
                    == Some(canonical_path(&repo.to_string_lossy()).as_str())
                {
                    return ctx.print(&existing, |p| {
                        output::success(format!(
                            "{} is already linked to project {} ({})",
                            repo.display(),
                            p.name,
                            p.key
                        ))
                    });
                }
            }
            let name = name.unwrap_or_else(|| {
                repo.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Project".into())
            });
            if ctx.gate(
                "create_project",
                json!({ "name": name, "key": key, "repo_path": repo.display().to_string() }),
            )? {
                return Ok(());
            }
            let p = t.create_project(
                actor,
                NewProject {
                    name,
                    key,
                    repo_path: Some(repo.display().to_string()),
                    ..Default::default()
                },
            )?;
            ctx.print(&p, |p| {
                output::success(format!(
                    "Linked {} to project {} ({})",
                    repo.display(),
                    p.name,
                    p.key
                ));
                println!("  Add tasks with: tudoli add \"Something to do #tag !high @tomorrow\"");
            })
        }

        Command::Project(cmd) => match cmd {
            ProjectCmd::List { archived } => {
                let list = t.list_projects(actor, archived)?;
                ctx.print(&list, |l| output::projects(l))
            }
            ProjectCmd::Add {
                name,
                key,
                repo,
                color,
                description,
                template,
            } => {
                if ctx.gate(
                    "create_project",
                    json!({ "name": name, "key": key, "repo_path": repo, "color": color, "description": description, "template": template }),
                )? {
                    return Ok(());
                }
                let p = t.create_project(
                    actor,
                    NewProject {
                        name,
                        key,
                        repo_path: repo.map(|r| r.display().to_string()),
                        color,
                        description,
                        icon: None,
                        template,
                    },
                )?;
                ctx.print(&p, |p| {
                    output::success(format!("Created project {} ({})", p.name, p.key))
                })
            }
            ProjectCmd::Templates => {
                let list = templates::list();
                ctx.print(&list, |l| {
                    for t in l {
                        println!("{:<10} {} — {}", t.id, t.name, t.description);
                    }
                })
            }
            ProjectCmd::Show { project } => {
                let p = t.get_project(actor, &project)?;
                ctx.print(&p, |p| output::projects(std::slice::from_ref(p)))
            }
            ProjectCmd::Edit {
                project,
                name,
                repo,
                color,
                description,
            } => {
                let patch = ProjectPatch {
                    name,
                    repo_path: none_or(repo),
                    color: none_or(color),
                    description: none_or(description),
                    ..Default::default()
                };
                let mut params = serde_json::to_value(&patch)?;
                params["project"] = json!(project);
                if ctx.gate("update_project", params)? {
                    return Ok(());
                }
                let p = t.update_project(actor, &project, patch)?;
                ctx.print(&p, |p| {
                    output::success(format!("Updated project {}", p.key))
                })
            }
            ProjectCmd::Archive { project } => {
                if ctx.gate(
                    "update_project",
                    json!({ "project": project, "archived": true }),
                )? {
                    return Ok(());
                }
                let p = t.update_project(
                    actor,
                    &project,
                    ProjectPatch {
                        archived: Some(true),
                        ..Default::default()
                    },
                )?;
                ctx.print(&p, |p| output::success(format!("Archived {}", p.key)))
            }
            ProjectCmd::Unarchive { project } => {
                if ctx.gate(
                    "update_project",
                    json!({ "project": project, "archived": false }),
                )? {
                    return Ok(());
                }
                let p = t.update_project(
                    actor,
                    &project,
                    ProjectPatch {
                        archived: Some(false),
                        ..Default::default()
                    },
                )?;
                ctx.print(&p, |p| output::success(format!("Unarchived {}", p.key)))
            }
            ProjectCmd::Delete { project, yes } => {
                if !yes {
                    return Err(Error::validation(
                        "this deletes the project and all its tasks; pass --yes to confirm",
                    ));
                }
                t.delete_project(actor, &project)?;
                ctx.print(&json!({ "deleted": project }), |_| {
                    output::success(format!("Deleted project {project}"))
                })
            }
        },

        Command::List(a) => {
            let mut filter = TaskFilter {
                project: ctx.project_or(a.all_projects),
                status: a.status,
                category: a
                    .category
                    .iter()
                    .map(|c| c.parse())
                    .collect::<Result<_>>()?,
                priority: a
                    .priority
                    .iter()
                    .map(|p| p.parse())
                    .collect::<Result<_>>()?,
                min_priority: a.min_priority.as_deref().map(str::parse).transpose()?,
                tags: a.tag,
                assignee: a.assignee,
                claimed_by: a.claimed_by,
                due_before: a.due_before,
                due_after: a.due_after,
                search: a.search,
                parent: a.parent,
                include_closed: a.all,
                blocked: if a.blocked {
                    Some(true)
                } else if a.ready {
                    Some(false)
                } else {
                    None
                },
                sort: match a.sort {
                    SortArg::Manual => SortKey::Manual,
                    SortArg::Priority => SortKey::Priority,
                    SortArg::Due => SortKey::Due,
                    SortArg::Created => SortKey::Created,
                    SortArg::Updated => SortKey::Updated,
                    SortArg::Title => SortKey::Title,
                },
                limit: a.limit,
                ..Default::default()
            };
            if a.today {
                filter.due_before = Some("today".into());
            }
            if a.overdue {
                filter.due_before = Some("yesterday".into());
            }
            let tasks = t.list_tasks(actor, &filter)?;
            let tree = !a.flat && filter.parent.is_none() && matches!(a.sort, SortArg::Manual);
            ctx.print(&tasks, |l| output::task_list(l, tree))
        }

        Command::Show { task } => {
            let d = t.get_task(actor, &task)?;
            ctx.print(&d, output::task_detail)
        }

        Command::Add(a) => {
            let text = a.text.join(" ");
            let fields: BTreeMap<String, Value> = a
                .field
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect();
            let input = NewTask {
                title: if a.raw { text.clone() } else { String::new() },
                description: a.description,
                project: if a.parent.is_some() {
                    None
                } else {
                    ctx.project.clone()
                },
                status: a.status,
                priority: a.priority.as_deref().map(str::parse).transpose()?,
                parent: a.parent,
                due: a.due,
                scheduled_start: a.start,
                scheduled_end: a.end,
                estimate_min: a.estimate,
                assignee: a.assign,
                recurrence: a.repeat,
                tags: a.tag,
                links: a.link,
                fields,
                reminders: a.remind,
                blocked_by: a.blocked_by,
                position: None,
            };
            let task = if a.raw {
                if ctx.gate("create_task", serde_json::to_value(&input)?)? {
                    return Ok(());
                }
                t.create_task(actor, input)?
            } else {
                // Quick-add tokens may name a project (^KEY), which must win over the default.
                let qa = quickadd::parse(&text);
                let input = if qa.project.is_some() {
                    NewTask {
                        project: None,
                        ..input
                    }
                } else {
                    input
                };
                let mut params = serde_json::to_value(&input)?;
                params["text"] = json!(text);
                if ctx.gate("quick_add", params)? {
                    return Ok(());
                }
                t.quick_add(actor, &text, input)?
            };
            ctx.print(&task, |t| {
                output::success(format!("Added {}", output::task_line(t, 0)))
            })
        }

        Command::Edit(a) => {
            let mut patch = TaskPatch {
                title: a.title,
                status: a.status,
                priority: a.priority.as_deref().map(str::parse).transpose()?,
                due: none_or(a.due),
                assignee: none_or(a.assign),
                parent: none_or(a.parent),
                project: a.to_project,
                recurrence: none_or(a.repeat),
                estimate_min: a.estimate.map(|e| (e > 0).then_some(e)),
                add_links: a.link,
                add_blocked_by: a.blocked_by,
                remove_blocked_by: a.unblock,
                fields: a
                    .field
                    .into_iter()
                    .map(|(k, v)| {
                        (
                            k,
                            if is_none(&v) {
                                Value::Null
                            } else {
                                Value::String(v)
                            },
                        )
                    })
                    .collect(),
                ..Default::default()
            };
            if let Some(d) = a.description {
                patch.description = Some(d);
            }
            if let Some(extra) = a.append {
                let current = t.get_task(actor, &a.task)?.task.description;
                let joined = if current.trim().is_empty() {
                    extra
                } else {
                    format!("{}\n\n{extra}", current.trim_end())
                };
                patch.description = Some(joined);
            }
            for tag in a.tag {
                if let Some(r) = tag.strip_prefix('-') {
                    patch.remove_tags.push(r.to_string());
                } else {
                    patch.add_tags.push(tag.trim_start_matches('+').to_string());
                }
            }
            if patch.is_empty() {
                return Err(Error::validation(
                    "nothing to change (see `tudoli edit --help`)",
                ));
            }
            let mut params = serde_json::to_value(&patch)?;
            params["ref"] = json!(a.task);
            if ctx.gate("update_task", params)? {
                return Ok(());
            }
            let task = t.update_task(actor, &a.task, patch)?;
            ctx.print(&task, |t| {
                output::success(format!("Updated {}", output::task_line(t, 0)))
            })
        }

        Command::Done { tasks } => {
            if tasks.is_empty() {
                return Err(Error::validation("which task? e.g. `tudoli done WEB-3`"));
            }
            if ctx.gate_many(
                "complete_task",
                tasks.iter().map(|r| json!({ "ref": r })).collect(),
            )? {
                return Ok(());
            }
            let mut results = Vec::new();
            for r in &tasks {
                results.push(t.complete_task(actor, r)?);
            }
            ctx.print(&results, |rs| {
                for r in rs {
                    output::success(format!("Done {}", output::task_line(&r.task, 0)));
                    if let Some(n) = &r.next {
                        println!("  ↻ next: {}", output::task_line(n, 0));
                    }
                }
            })
        }

        Command::Reopen { task } => {
            if ctx.gate("reopen_task", json!({ "ref": task }))? {
                return Ok(());
            }
            let task = t.reopen_task(actor, &task)?;
            ctx.print(&task, |t| {
                output::success(format!("Reopened {}", output::task_line(t, 0)))
            })
        }

        Command::Delete { tasks } => {
            if tasks.is_empty() {
                return Err(Error::validation("which task? e.g. `tudoli rm WEB-3`"));
            }
            if ctx.gate_many(
                "delete_task",
                tasks.iter().map(|r| json!({ "ref": r })).collect(),
            )? {
                return Ok(());
            }
            let mut deleted = Vec::new();
            for r in &tasks {
                deleted.push(t.delete_task(actor, r)?);
            }
            ctx.print(&deleted, |ds| {
                for d in ds {
                    output::success(format!("Deleted {} {}", d.reference, d.title));
                }
            })
        }

        Command::Comment { task, text } => {
            let c = t.add_comment(actor, &task, &text.join(" "))?;
            ctx.print(&c, |_| output::success(format!("Commented on {task}")))
        }

        Command::Schedule(a) => {
            let mut params = json!({ "ref": a.task });
            if a.clear {
                params["due"] = Value::Null;
                params["start"] = Value::Null;
                params["recurrence"] = Value::Null;
            }
            for (key, v) in [
                ("due", a.due),
                ("start", a.start),
                ("end", a.end),
                ("recurrence", a.repeat),
                ("remind", a.remind),
            ] {
                if let Some(v) = v {
                    params[key] = if is_none(&v) { Value::Null } else { json!(v) };
                }
            }
            if let Some(d) = a.duration {
                params["duration_min"] = json!(d);
            }
            if params.as_object().is_some_and(|o| o.len() == 1) {
                return Err(Error::validation(
                    "nothing to schedule (use --due, --start, --remind, --repeat or --clear)",
                ));
            }
            let res = api::dispatch(t, actor, "schedule_task", params)?;
            ctx.print(&res, |r| {
                if let Ok(task) = serde_json::from_value::<Task>(r["task"].clone()) {
                    output::success(format!("Scheduled {}", output::task_line(&task, 0)));
                }
                if r["reminder"].is_object() {
                    println!("  ⏰ reminder set");
                }
            })
        }

        Command::Agenda {
            days,
            from,
            all_projects,
        } => {
            let from = from
                .map(|f| dates::parse(&f).map(|d| d.at.with_timezone(&chrono::Local).date_naive()))
                .transpose()?;
            let project = ctx.project_or(all_projects);
            let agenda = t.agenda(actor, from, days, project.as_deref())?;
            ctx.print(&agenda, |a| output::agenda(a))
        }

        Command::Queue(q) => {
            let filter = queue_filter(&ctx, &q);
            let tasks = t.agent_queue(actor, &filter, q.unassigned)?;
            ctx.print(&tasks, |l| output::task_list(l, false))
        }

        Command::Next { claim, queue } => {
            let filter = queue_filter(&ctx, &queue);
            let task = if claim {
                t.claim_next(actor, &filter, queue.unassigned)?
            } else {
                t.agent_queue(actor, &filter, queue.unassigned)?
                    .into_iter()
                    .next()
            };
            ctx.print(&task, |task| match task {
                Some(task) if claim => {
                    output::success(format!("Claimed {}", output::task_line(task, 0)));
                    println!("  Details: tudoli show {}", task.reference);
                }
                Some(task) => println!("{}", output::task_line(task, 0)),
                None => println!("Queue is empty."),
            })
        }

        Command::Claim { task } => {
            let task = t.claim_task(actor, &task)?;
            ctx.print(&task, |t| {
                output::success(format!("Claimed {}", output::task_line(t, 0)))
            })
        }

        Command::Release { task, keep_status } => {
            let task = t.release_task(actor, &task, keep_status)?;
            ctx.print(&task, |t| {
                output::success(format!("Released {}", output::task_line(t, 0)))
            })
        }

        Command::Context { all_projects } => {
            let project = ctx.project_or(all_projects);
            let c = t.context(actor, project.as_deref())?;
            ctx.print(&c, output::context)
        }

        Command::Log {
            since,
            actor: who,
            task,
            limit,
        } => {
            let filter = EventFilter {
                since,
                actor: who,
                entity: task.as_ref().map(|_| "task".to_string()),
                entity_id: task.as_deref().map(|r| t.resolve_task(r)).transpose()?,
                limit: Some(limit),
                ..Default::default()
            };
            let events = t.list_events(actor, &filter)?;
            ctx.print(&events, |e| output::events(e))
        }

        Command::Tags => {
            let tags = t.list_tags(actor)?;
            ctx.print(&tags, |tags| {
                for tag in tags {
                    println!("#{:<20} {} open", tag.name, tag.open_tasks);
                }
            })
        }

        Command::Statuses => {
            let pid = ctx
                .project
                .as_deref()
                .map(|p| t.find_project(p).map(|p| p.id))
                .transpose()?;
            let statuses = t.list_statuses(pid)?;
            ctx.print(&statuses, |list| {
                for s in list {
                    println!("{:<14} {}", s.name, s.category.as_str());
                }
            })
        }

        Command::Field(cmd) => match cmd {
            FieldCmd::List => {
                let pid = ctx
                    .project
                    .as_deref()
                    .map(|p| t.find_project(p).map(|p| p.id))
                    .transpose()?;
                let fields = t.list_field_defs(pid)?;
                ctx.print(&fields, |list| {
                    for f in list {
                        let opts = if f.options.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", f.options.join(", "))
                        };
                        println!("#{:<4} {:<20} {}{opts}", f.id, f.name, f.kind.as_str());
                    }
                })
            }
            FieldCmd::Add {
                name,
                kind,
                options,
                only_project,
            } => {
                let project_id = only_project
                    .map(|p| t.find_project(&p).map(|p| p.id))
                    .transpose()?;
                let kind = match kind {
                    FieldKindArg::Text => FieldKind::Text,
                    FieldKindArg::Number => FieldKind::Number,
                    FieldKindArg::Select => FieldKind::Select,
                    FieldKindArg::Date => FieldKind::Date,
                    FieldKindArg::Bool => FieldKind::Bool,
                    FieldKindArg::Url => FieldKind::Url,
                };
                let def = NewFieldDef {
                    name,
                    kind,
                    project_id,
                    options,
                };
                if ctx.gate("create_field", serde_json::to_value(&def)?)? {
                    return Ok(());
                }
                let f = t.create_field_def(actor, def)?;
                ctx.print(&f, |f| {
                    output::success(format!("Created field {} ({})", f.name, f.kind.as_str()))
                })
            }
            FieldCmd::Delete { id } => {
                if ctx.gate("delete_field", json!({ "id": id }))? {
                    return Ok(());
                }
                t.delete_field_def(actor, id)?;
                ctx.print(&json!({ "deleted": id }), |_| {
                    output::success("Deleted field")
                })
            }
        },

        Command::Agent(cmd) => agent_cmd(&ctx, cmd),

        Command::Api {
            method,
            params,
            list,
        } => {
            if list || method.is_none() {
                return ctx.print(&api::METHODS, |m| {
                    for name in m.iter() {
                        println!("{name}");
                    }
                });
            }
            let params: Value = match params {
                Some(p) => serde_json::from_str(&p)
                    .map_err(|e| Error::validation(format!("params must be JSON: {e}")))?,
                None => json!({}),
            };
            let out = api::dispatch(t, actor, method.as_deref().unwrap_or_default(), params)?;
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(())
        }

        Command::Dispatch(a) => {
            let db_path = t
                .path()
                .map(std::path::Path::to_path_buf)
                .ok_or_else(|| Error::validation("dispatch needs a database file"))?;
            let run = t.prepare_run(
                actor,
                DispatchRequest {
                    task: a.task,
                    agent: a.with,
                    worktree: Some(!a.no_worktree),
                    command: a.command,
                    ..Default::default()
                },
            )?;
            if !ctx.json {
                println!(
                    "▶ run #{}: {} on {} in {}",
                    run.id, run.agent, run.task_ref, run.cwd
                );
            }
            let json = ctx.json;
            let finished = execute_run(&db_path, run.id, &mut |line| {
                if !json {
                    println!("│ {line}");
                }
            })?;
            ctx.print(&finished, output::run_summary)?;
            if finished.status != RunStatus::Succeeded {
                std::process::exit(1);
            }
            Ok(())
        }

        Command::Runs(cmd) => match cmd {
            RunsCmd::List { task, limit } => {
                let runs = t.list_runs(
                    actor,
                    &RunFilter {
                        task,
                        limit: Some(limit),
                        ..Default::default()
                    },
                )?;
                ctx.print(&runs, |l| output::runs(l))
            }
            RunsCmd::Show { id } => {
                t.list_runs(actor, &RunFilter::default())?;
                let run = t.get_run(id)?;
                ctx.print(&run, output::run_summary)
            }
            RunsCmd::Log { id, lines } => {
                let log = t.run_log(actor, id, lines)?;
                if ctx.json {
                    println!("{}", json!({ "id": id, "log": log }));
                } else {
                    println!("{log}");
                }
                Ok(())
            }
            RunsCmd::Cancel { id, force } => {
                let run = t.cancel_run(actor, id, force)?;
                ctx.print(&run, |r| {
                    output::success(format!(
                        "Cancelled run #{} ({} on {})",
                        r.id, r.agent, r.task_ref
                    ))
                })
            }
            RunsCmd::Test { agent, command } => {
                let detail = t.test_agent_command(actor, &agent, command.as_deref())?;
                ctx.print(&json!({ "ok": true, "detail": detail }), |_| {
                    output::success(&detail)
                })
            }
        },

        Command::Review(cmd) => match cmd {
            ReviewCmd::List { all, actor: who } => {
                let list = t.list_proposals(
                    actor,
                    &ProposalFilter {
                        status: (!all).then_some(ProposalStatus::Pending),
                        actor: who,
                        limit: None,
                    },
                )?;
                ctx.print(&list, |l| output::proposals(l))
            }
            ReviewCmd::Approve { ids } => {
                let done = decide(&ctx, ids, true, None)?;
                ctx.print(&done, |l| output::proposals(l))
            }
            ReviewCmd::Reject { ids, note } => {
                let done = decide(&ctx, ids, false, note)?;
                ctx.print(&done, |l| output::proposals(l))
            }
        },

        Command::Day(a) => {
            let plan = t.plan_day(
                actor,
                PlanDayRequest {
                    date: a.date,
                    start: a.start,
                    end: a.end,
                },
            )?;
            if !a.apply {
                return ctx.print(&plan, output::day_plan);
            }
            let input = ApplyDayPlan {
                blocks: plan
                    .blocks
                    .iter()
                    .map(|b| ApplyBlock {
                        reference: b.reference.clone(),
                        start: b.start.to_rfc3339(),
                        end: b.end.to_rfc3339(),
                    })
                    .collect(),
                defer: if a.defer_rest {
                    plan.leftovers.iter().map(|l| l.reference.clone()).collect()
                } else {
                    Vec::new()
                },
                defer_to: None,
            };
            if input.blocks.is_empty() && input.defer.is_empty() {
                return ctx.print(&plan, output::day_plan);
            }
            if ctx.gate("apply_day_plan", serde_json::to_value(&input)?)? {
                return Ok(());
            }
            let res = t.apply_day_plan(actor, input)?;
            ctx.print(&res, |r| {
                output::success(format!(
                    "Scheduled {} task(s){}",
                    r.scheduled.len(),
                    if r.deferred.is_empty() {
                        String::new()
                    } else {
                        format!(", moved {} to tomorrow", r.deferred.len())
                    }
                ));
            })
        }

        Command::Habit(cmd) => {
            let call = |method: &str, params: Value| api::dispatch(t, actor, method, params);
            let find = |q: &str| -> Result<i64> {
                if let Ok(id) = q.parse::<i64>() {
                    return Ok(id);
                }
                let all = t.list_habits(actor, true, None)?;
                let hits: Vec<&Habit> = all
                    .iter()
                    .filter(|h| h.name.to_lowercase().contains(&q.to_lowercase()))
                    .collect();
                match hits.as_slice() {
                    [h] => Ok(h.id),
                    [] => Err(Error::not_found(format!("habit '{q}'"))),
                    many => Err(Error::Conflict(format!(
                        "'{q}' matches {} habits: {}",
                        many.len(),
                        many.iter()
                            .map(|h| h.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))),
                }
            };
            match cmd {
                HabitCmd::List { all } => {
                    let list = t.list_habits(actor, all, None)?;
                    ctx.print(&list, |l| output::habits(l))
                }
                HabitCmd::Add {
                    name,
                    days,
                    times,
                    project,
                } => {
                    let out = call(
                        "create_habit",
                        json!({ "name": name, "days": days, "target": times, "project": project }),
                    )?;
                    ctx.print(&out, |o| {
                        output::success(format!("Tracking {}", o["name"].as_str().unwrap_or("")))
                    })
                }
                HabitCmd::Check { habit, day, note } => {
                    let id = find(&habit)?;
                    let out = call("check_habit", json!({ "id": id, "day": day, "note": note }))?;
                    ctx.print(&out, |o| {
                        output::success(format!(
                            "{} — streak {}",
                            o["name"].as_str().unwrap_or(""),
                            o["streak"]
                        ))
                    })
                }
                HabitCmd::Uncheck { habit, day } => {
                    let id = find(&habit)?;
                    let out = call("uncheck_habit", json!({ "id": id, "day": day }))?;
                    ctx.print(&out, |o| {
                        output::success(format!("Unchecked {}", o["name"].as_str().unwrap_or("")))
                    })
                }
                HabitCmd::Remove { habit } => {
                    let id = find(&habit)?;
                    let out = call("delete_habit", json!({ "id": id }))?;
                    ctx.print(&out, |_| output::success("Deleted"))
                }
            }
        }

        Command::Dep(cmd) => {
            let (method, a, b) = match &cmd {
                DepCmd::Add { task, blocker } => ("add_dependency", task, blocker),
                DepCmd::Remove { task, blocker } => ("remove_dependency", task, blocker),
            };
            if ctx.gate(method, json!({ "ref": a, "blocked_by": b }))? {
                return Ok(());
            }
            let task = match cmd {
                DepCmd::Add { task, blocker } => t.add_dependency(actor, &task, &blocker)?,
                DepCmd::Remove { task, blocker } => t.remove_dependency(actor, &task, &blocker)?,
            };
            ctx.print(&task, |t| output::success(output::task_line(t, 0)))
        }

        Command::Plan(a) if a.with.is_some() => {
            let db_path = t
                .path()
                .map(std::path::Path::to_path_buf)
                .ok_or_else(|| Error::validation("planning needs a database file"))?;
            let started = t.prepare_plan(
                actor,
                PlanRequest {
                    goal: a.goal.clone().unwrap_or_default(),
                    description: a.description.clone(),
                    project: ctx.project.clone(),
                    agent: a.with.clone().unwrap_or_default(),
                    worktree: None,
                    command: a.command.clone(),
                },
            )?;
            let run = started.run;
            if !ctx.json {
                println!(
                    "▶ planning {}: {} explores the repository ({})",
                    started.task.reference, run.agent, run.cwd
                );
            }
            let json = ctx.json;
            let finished = execute_run(&db_path, run.id, &mut |line| {
                if !json {
                    println!("│ {line}");
                }
            })?;
            let goal = t.get_task(actor, &started.task.reference)?;
            ctx.print(&(&finished, &goal), |(r, g)| {
                output::run_summary(r);
                println!("{}", output::task_line(&g.task, 0));
                for s in &g.subtasks {
                    println!("{}", output::task_line(s, 1));
                }
            })?;
            if finished.status != RunStatus::Succeeded {
                std::process::exit(1);
            }
            Ok(())
        }

        Command::Plan(a) => {
            let input = plan_input(&ctx, a)?;
            if ctx.gate("create_plan", serde_json::to_value(&input)?)? {
                return Ok(());
            }
            let res = t.create_plan(actor, input)?;
            ctx.print(&res, |r| {
                output::success(format!("Planned {}", output::task_line(&r.goal, 0)));
                for s in &r.steps {
                    println!("{}", output::task_line(s, 1));
                }
            })
        }

        Command::Instructions => {
            print!("{}", instructions::text(ctx.project.as_deref()));
            Ok(())
        }

        Command::Export => {
            println!("{}", serde_json::to_string_pretty(&t.export()?)?);
            Ok(())
        }
        Command::Proofroom(cmd) => proofroom_cmd(&ctx, cmd),
    }
}

fn proofroom_cmd(ctx: &Ctx, cmd: ProofroomCmd) -> Result<()> {
    use std::sync::Arc;
    use tudoli_proofroom::{KeyringStore, ProofroomConfig, ProofroomService, SETTING_KEY};
    if ctx.actor.is_agent() {
        return Err(Error::PermissionDenied {
            agent: ctx.actor.to_string(),
            action: "configure or run the Proofroom sync".into(),
        });
    }
    let t = &ctx.t;
    let svc = ProofroomService::new(Arc::new(KeyringStore));
    match cmd {
        ProofroomCmd::Status => {
            let s = svc.call_with(t, "proofroom_status", Value::Null)?;
            ctx.print(&s, |s| {
                let cfg = &s["config"];
                println!(
                    "Proofroom: {}  (background sync {})",
                    cfg["url"]
                        .as_str()
                        .filter(|u| !u.is_empty())
                        .unwrap_or("not set"),
                    if cfg["enabled"] == true { "on" } else { "off" }
                );
                println!(
                    "Token: {}",
                    if s["has_token"] == true {
                        "saved"
                    } else {
                        "missing (tudoli proofroom login)"
                    }
                );
                match s["last_sync"].get("at").and_then(Value::as_str) {
                    Some(at) => println!(
                        "Last sync: {at}, {} change(s)",
                        s["last_sync"]["changes"].as_i64().unwrap_or(0)
                    ),
                    None => println!("Last sync: never"),
                }
            })
        }
        ProofroomCmd::Url { url, off } => {
            let mut cfg = ProofroomConfig::load(t)?;
            cfg.url = url.trim().trim_end_matches('/').to_string();
            cfg.enabled = !off;
            t.set_setting(&ctx.actor, SETTING_KEY, serde_json::to_value(&cfg)?)?;
            ctx.print(&cfg, |c| {
                output::success(format!("Proofroom address set to {}", c.url))
            })
        }
        ProofroomCmd::Login => {
            eprintln!("Paste the Proofroom agent token and press Enter:");
            let mut token = String::new();
            std::io::stdin().read_line(&mut token)?;
            let s = svc.call_with(
                t,
                "proofroom_set_token",
                serde_json::json!({ "token": token.trim() }),
            )?;
            ctx.print(&s, |_| {
                output::success("Token saved in the system keychain")
            })
        }
        ProofroomCmd::Logout => {
            let s = svc.call_with(t, "proofroom_delete_token", Value::Null)?;
            ctx.print(&s, |_| output::success("Token removed"))
        }
        ProofroomCmd::Test => {
            let s = svc.call_with(t, "proofroom_test", Value::Null)?;
            ctx.print(&s, |s| {
                output::success(format!(
                    "Connected as agent {}",
                    s["agent"].as_str().unwrap_or("?")
                ))
            })
        }
        ProofroomCmd::Sync => {
            let r = svc.sync(t)?;
            ctx.print(&r, |r| {
                for l in &r.linked {
                    println!("linked {l}");
                }
                for c in &r.changes {
                    println!("{c}");
                }
                for x in &r.reports {
                    println!("inbox: {x}");
                }
                if !r.unknown_refs.is_empty() {
                    println!("unknown references: {}", r.unknown_refs.join(", "));
                }
                output::success(format!("Synced ({} change(s))", r.changes.len()));
            })
        }
    }
}

/// Build a plan from `--file` JSON or from `goal` + `--step` arguments.
fn plan_input(ctx: &Ctx, a: PlanArgs) -> Result<PlanInput> {
    let mut input: PlanInput = if let Some(file) = &a.file {
        let text = if file == "-" {
            let mut buf = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)?;
            buf
        } else {
            std::fs::read_to_string(file)?
        };
        serde_json::from_str(&text)
            .map_err(|e| Error::validation(format!("invalid plan JSON: {e}")))?
    } else {
        let mut steps = Vec::new();
        for raw in &a.steps {
            let (title, deps) = match raw.split_once("<-") {
                Some((title, deps)) => {
                    let mut idx = Vec::new();
                    for d in deps.split([',', ' ']).filter(|d| !d.is_empty()) {
                        let n: usize = d.parse().map_err(|_| {
                            Error::validation(format!("bad step number '{d}' in '{raw}'"))
                        })?;
                        if n == 0 {
                            return Err(Error::validation("step numbers are 1-based"));
                        }
                        idx.push(n - 1);
                    }
                    (title.trim().to_string(), idx)
                }
                None => (raw.trim().to_string(), Vec::new()),
            };
            steps.push(PlanStep {
                title,
                depends_on: deps,
                ..Default::default()
            });
        }
        PlanInput {
            goal: a.goal.clone().unwrap_or_default(),
            steps,
            ..Default::default()
        }
    };
    if let Some(g) = a.goal.filter(|g| !g.is_empty()) {
        input.goal = g;
    }
    input.parent = a.into.or(input.parent);
    input.description = a.description.or(input.description);
    input.due = a.due.or(input.due);
    input.assignee = a.assign.or(input.assignee);
    if let Some(p) = a.priority {
        input.priority = Some(p.parse()?);
    }
    input.tags.extend(a.tag);
    if input.project.is_none() {
        input.project = ctx.project.clone();
    }
    Ok(input)
}

fn decide(
    ctx: &Ctx,
    ids: Vec<String>,
    approve: bool,
    note: Option<String>,
) -> Result<Vec<Proposal>> {
    let t = &ctx.t;
    let ids: Vec<i64> = if ids.iter().any(|i| i == "all") {
        t.list_proposals(
            &ctx.actor,
            &ProposalFilter {
                status: Some(ProposalStatus::Pending),
                ..Default::default()
            },
        )?
        .into_iter()
        .map(|p| p.id)
        .collect()
    } else {
        ids.iter()
            .map(|i| {
                i.trim_start_matches('#')
                    .parse()
                    .map_err(|_| Error::validation(format!("invalid proposal id '{i}'")))
            })
            .collect::<Result<_>>()?
    };
    ids.into_iter()
        .map(|id| t.decide_proposal(&ctx.actor, id, approve, note.clone()))
        .collect()
}

fn queue_filter(ctx: &Ctx, q: &QueueArgs) -> TaskFilter {
    TaskFilter {
        project: ctx.project_or(q.all_projects),
        tags: q.tag.clone(),
        limit: q.limit,
        ..Default::default()
    }
}

fn parse_caps(list: &[String]) -> Result<Vec<Capability>> {
    let mut out = Vec::new();
    for c in list.iter().flat_map(|c| c.split(',')) {
        if c.eq_ignore_ascii_case("all") {
            out.extend(Capability::ALL);
        } else {
            out.push(c.parse()?);
        }
    }
    Ok(out)
}

fn agent_cmd(ctx: &Ctx, cmd: AgentCmd) -> Result<()> {
    let t = &ctx.t;
    let actor = &ctx.actor;
    let current = |name: &str| -> Result<AgentPolicy> {
        Ok(match t.get_agent(name) {
            Ok(a) => a.policy,
            Err(Error::NotFound(_)) => t.default_agent_policy()?,
            Err(e) => return Err(e),
        })
    };
    let show = |a: &Agent| output::agents(std::slice::from_ref(a));
    match cmd {
        AgentCmd::List => {
            let agents = t.list_agents()?;
            ctx.print(&agents, |a| {
                output::agents(a);
                if let Ok(p) = t.default_agent_policy() {
                    let allowed: Vec<&str> = Capability::ALL
                        .iter()
                        .filter(|c| p.permissions.allows(**c))
                        .map(|c| c.as_str())
                        .collect();
                    println!("\ndefault policy: {}", allowed.join(", "));
                }
            })
        }
        AgentCmd::Allow { name, capabilities } => {
            let mut policy = current(&name)?;
            for c in parse_caps(&capabilities)? {
                policy.permissions.set(c, true);
            }
            let a = t.set_agent_policy(actor, &name, Some(policy))?;
            ctx.print(&a, show)
        }
        AgentCmd::Deny { name, capabilities } => {
            let mut policy = current(&name)?;
            for c in parse_caps(&capabilities)? {
                policy.permissions.set(c, false);
            }
            let a = t.set_agent_policy(actor, &name, Some(policy))?;
            ctx.print(&a, show)
        }
        AgentCmd::Scope { name, projects } => {
            let mut policy = current(&name)?;
            policy.projects = if projects.iter().any(|p| p.eq_ignore_ascii_case("all")) {
                None
            } else {
                Some(
                    projects
                        .iter()
                        .flat_map(|p| p.split(','))
                        .map(|p| t.find_project(p).map(|p| p.key))
                        .collect::<Result<_>>()?,
                )
            };
            let a = t.set_agent_policy(actor, &name, Some(policy))?;
            ctx.print(&a, show)
        }
        AgentCmd::Autonomy { name, level } => {
            let mut policy = current(&name)?;
            policy.autonomy = level.parse()?;
            let a = t.set_agent_policy(actor, &name, Some(policy))?;
            ctx.print(&a, show)
        }
        AgentCmd::Reset { name } => {
            let a = t.set_agent_policy(actor, &name, None)?;
            ctx.print(&a, show)
        }
        AgentCmd::Default {
            allow,
            deny,
            autonomy,
        } => {
            let mut policy = t.default_agent_policy()?;
            if !allow.is_empty() || !deny.is_empty() || autonomy.is_some() {
                if let Some(level) = &autonomy {
                    policy.autonomy = level.parse()?;
                }
                for c in parse_caps(&allow)? {
                    policy.permissions.set(c, true);
                }
                for c in parse_caps(&deny)? {
                    policy.permissions.set(c, false);
                }
                policy = t.set_default_agent_policy(actor, policy)?;
            }
            ctx.print(&policy, |p| {
                for c in Capability::ALL {
                    println!(
                        "{:<10} {}",
                        c.as_str(),
                        if p.permissions.allows(c) {
                            "allowed"
                        } else {
                            "denied"
                        }
                    );
                }
            })
        }
        AgentCmd::Remove { name } => {
            t.remove_agent(actor, &name)?;
            ctx.print(&json!({ "removed": name }), |_| {
                output::success(format!("Removed agent {name}"))
            })
        }
    }
}
