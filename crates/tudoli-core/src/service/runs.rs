//! Agent dispatch: start an agent process for a task, track it, cancel it.
//!
//! `prepare_run` claims the task for the agent, creates an isolated git worktree (default) and a
//! `runs` row; `execute_run` spawns the agent, streams its output to a log file and finalizes the
//! run. The desktop app runs `execute_run` on a background thread (`start_run`); the CLI runs it
//! in the foreground. Both identify the agent through `TUDOLI_AGENT`, so everything it does is
//! attributed to it and subject to its permissions and autonomy level.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

use super::{in_tx, Tudoli};
use crate::db::{self, ts};
use crate::error::{Error, Result};
use crate::models::{
    validate_agent_name, Actor, DispatchRequest, NewTask, PlanRequest, PlanStarted, Run, RunFilter,
    RunPurpose, RunStatus, TaskDetail,
};
use crate::runner::{self, PromptMode};

const RUN_SELECT: &str = "SELECT r.*, p.key || '-' || t.number AS task_ref, t.title AS task_title
    FROM runs r JOIN tasks t ON t.id = r.task_id JOIN projects p ON p.id = t.project_id";

fn run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Run> {
    let status: String = row.get("status")?;
    Ok(Run {
        id: row.get("id")?,
        task_ref: row.get("task_ref")?,
        task_title: row.get("task_title")?,
        agent: row.get("agent")?,
        purpose: if row.get::<_, String>("purpose")? == "plan" {
            RunPurpose::Plan
        } else {
            RunPurpose::Work
        },
        command: row.get("command")?,
        cwd: row.get("cwd")?,
        worktree: row.get("worktree")?,
        branch: row.get("branch")?,
        pid: row.get("pid")?,
        status: status.parse().unwrap_or(RunStatus::Failed),
        exit_code: row.get("exit_code")?,
        error: row.get("error")?,
        log_path: row.get("log_path")?,
        started_at: db::parse_ts(&row.get::<_, String>("started_at")?),
        ended_at: db::parse_ts_opt(row.get("ended_at")?),
    })
}

fn user_only(actor: &Actor, what: &str) -> Result<()> {
    match actor {
        Actor::User => Ok(()),
        Actor::Agent(name) => Err(Error::PermissionDenied {
            agent: name.clone(),
            action: what.to_string(),
        }),
    }
}

/// Folders searched before `PATH` when launching agents: where the `tudoli` binary lives, so
/// agents can always call `tudoli` even if it is not installed system-wide.
pub fn tool_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(d) = std::env::var_os("TUDOLI_BIN_DIR").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d));
    }
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        dirs.push(d);
    }
    dirs
}

fn prompt_path(log_path: &str) -> PathBuf {
    PathBuf::from(log_path).with_extension("prompt.md")
}

impl Tudoli {
    fn data_dir(&self) -> PathBuf {
        match self.path().and_then(Path::parent) {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => std::env::temp_dir().join("tudoli"),
        }
    }

    /// Command template for an agent: the user's setting, else the built-in default.
    pub fn dispatch_command_for(&self, agent: &str) -> Result<String> {
        let configured = self
            .get_setting("dispatch.agents")?
            .and_then(|v| {
                v.get(agent)
                    .and_then(|a| a.get("command"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .filter(|c| !c.trim().is_empty());
        configured
            .or_else(|| runner::default_command(agent).map(str::to_string))
            .ok_or_else(|| {
                Error::validation(format!(
                    "no command configured for agent '{agent}' — set one in Settings → Agents → Dispatch (e.g. `myagent --prompt-file {{prompt_file}}`)"
                ))
            })
    }

    /// Built-in default command templates (shown as placeholders in the settings).
    pub fn dispatch_defaults(&self) -> BTreeMap<String, String> {
        ["claude", "codex"]
            .iter()
            .filter_map(|a| runner::default_command(a).map(|c| (a.to_string(), c.to_string())))
            .collect()
    }

    pub fn test_agent_command(
        &self,
        actor: &Actor,
        agent: &str,
        command: Option<&str>,
    ) -> Result<String> {
        user_only(actor, "test agent commands")?;
        let template = match command.filter(|c| !c.trim().is_empty()) {
            Some(c) => c.to_string(),
            None => self.dispatch_command_for(agent)?,
        };
        runner::probe_command(&template, &tool_dirs())
    }

    pub fn get_run(&self, id: i64) -> Result<Run> {
        self.conn
            .query_row(&format!("{RUN_SELECT} WHERE r.id = ?1"), [id], run_from_row)
            .optional()?
            .ok_or_else(|| Error::not_found(format!("run #{id}")))
    }

    pub fn list_runs(&self, actor: &Actor, filter: &RunFilter) -> Result<Vec<Run>> {
        user_only(actor, "list runs")?;
        let _ = self.reconcile_runs();
        let mut clauses = vec!["1 = 1".to_string()];
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(s) = filter.status {
            clauses.push("r.status = ?".into());
            args.push(s.as_str().to_string().into());
        }
        if let Some(t) = filter.task.as_deref().filter(|t| !t.is_empty()) {
            clauses.push("r.task_id = ?".into());
            args.push(self.resolve_task(t)?.into());
        }
        let limit = filter.limit.unwrap_or(100).clamp(1, 500);
        let sql = format!(
            "{RUN_SELECT} WHERE {} ORDER BY (r.status = 'running') DESC, r.id DESC LIMIT {limit}",
            clauses.join(" AND ")
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), run_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Last `tail` lines of a run's log (at most the final 256 KiB).
    pub fn run_log(&self, actor: &Actor, id: i64, tail: usize) -> Result<String> {
        user_only(actor, "read run logs")?;
        let run = self.get_run(id)?;
        let mut file = match std::fs::File::open(&run.log_path) {
            Ok(f) => f,
            Err(_) => return Ok(String::new()),
        };
        let len = file.metadata()?.len();
        let max = 256 * 1024;
        if len > max {
            std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(len - max))?;
        }
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        let text = String::from_utf8_lossy(&buf);
        let lines: Vec<&str> = text.lines().collect();
        let start = lines.len().saturating_sub(tail.clamp(1, 5000));
        Ok(lines[start..].join("\n"))
    }

    /// Claim the task for the agent, set up the worktree and record the run (status `running`).
    pub fn prepare_run(&self, actor: &Actor, req: DispatchRequest) -> Result<Run> {
        user_only(actor, "dispatch agents")?;
        let agent = req.agent.trim().to_string();
        if agent.is_empty() {
            return Err(Error::validation("choose which agent to run"));
        }
        validate_agent_name(&agent)?;
        let task_id = self.resolve_task(&req.task)?;
        let task = self.task_by_id(task_id)?;
        if task.category.is_closed() {
            return Err(Error::Conflict(format!(
                "{} is already {}",
                task.reference, task.status
            )));
        }
        let project = self.project_by_id(task.project_id)?;
        let planning = req.purpose == RunPurpose::Plan;
        // Life-area projects have no repository: a planning agent works in an empty scratch folder.
        let scratch = planning && project.repo_path.is_none();
        let repo = if scratch {
            let dir = self.data_dir().join("scratch").join(&project.key);
            std::fs::create_dir_all(&dir)?;
            dir
        } else {
            project
                .repo_path
                .as_deref()
                .map(PathBuf::from)
                .ok_or_else(|| {
                    Error::validation(format!(
                        "project {} has no repository path — link one in Settings → Projects or run `tudoli init` in the repo",
                        project.key
                    ))
                })?
        };
        if !repo.is_dir() {
            return Err(Error::validation(format!(
                "repository folder {} does not exist",
                repo.display()
            )));
        }
        let use_worktree = req.worktree.unwrap_or(true) && !scratch;
        if use_worktree && !runner::is_git_repo(&repo) {
            return Err(Error::validation(format!(
                "{} is not a git repository — dispatch without a worktree or run `git init` first",
                repo.display()
            )));
        }

        let template = match req
            .command
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            Some(c) => c.to_string(),
            None => self.dispatch_command_for(&agent)?,
        };
        let args = runner::split_command(&template)?;
        if runner::resolve_program(&args[0], &tool_dirs(), None).is_none() {
            return Err(Error::not_found(format!(
                "'{}' was not found on PATH — install it or change the command in Settings → Agents → Dispatch",
                args[0]
            )));
        }

        let agent_actor = Actor::Agent(agent.clone());
        // Planning agents don't take the task (they only add steps under it).
        if !planning {
            self.claim_task(&agent_actor, &task.reference)?;
        }

        let runs_dir = self.data_dir().join("runs");
        std::fs::create_dir_all(&runs_dir)?;
        let run_id = in_tx(&self.conn, || {
            self.conn.execute(
                "INSERT INTO runs (task_id, agent, purpose, command, cwd, log_path, started_at) VALUES (?1, ?2, ?3, ?4, ?5, '', ?6)",
                params![
                    task_id,
                    agent,
                    req.purpose.as_str(),
                    template,
                    repo.to_string_lossy(),
                    ts(Utc::now())
                ],
            )?;
            let id = self.conn.last_insert_rowid();
            let log = runs_dir.join(format!("{id}.log"));
            self.conn.execute(
                "UPDATE runs SET log_path = ?1 WHERE id = ?2",
                params![log.to_string_lossy(), id],
            )?;
            self.emit(
                actor,
                "run.started",
                "run",
                Some(id),
                if planning {
                    format!("{agent} is planning {}", task.reference)
                } else {
                    format!("Started {agent} on {}", task.reference)
                },
                json!({ "ref": task.reference, "agent": agent }),
            )?;
            Ok(id)
        })?;

        let setup = (|| -> Result<(PathBuf, Option<String>)> {
            let log = runs_dir.join(format!("{run_id}.log"));
            std::fs::write(&log, "")?;
            let detail = self.get_task(&Actor::User, &task.reference)?;
            let prompt = if planning {
                let ctx = if scratch {
                    format!(
                        "This is a personal, non-code project ({}): there is no repository. Plan from the goal and the project description alone; the steps are real-life actions, not programming work.",
                        project.name
                    )
                } else {
                    crate::repo::scan(&repo)?.to_prompt(150)
                };
                build_plan_prompt(&detail, &agent, &ctx, !scratch)
            } else {
                build_prompt(&detail, &agent)
            };
            std::fs::write(prompt_path(&log.to_string_lossy()), prompt)?;
            if use_worktree {
                let suffix = if planning { "-plan" } else { "" };
                let branch = format!("tudoli/{}{suffix}", task.reference);
                let dir = self
                    .data_dir()
                    .join("worktrees")
                    .join(&project.key)
                    .join(format!("{}{suffix}", task.reference));
                runner::ensure_worktree(&repo, &dir, &branch)?;
                Ok((dir, Some(branch)))
            } else {
                Ok((repo.clone(), None))
            }
        })();
        match setup {
            Ok((cwd, branch)) => {
                self.conn.execute(
                    "UPDATE runs SET cwd = ?1, worktree = ?2, branch = ?3 WHERE id = ?4",
                    params![
                        cwd.to_string_lossy(),
                        branch.as_ref().map(|_| cwd.to_string_lossy().to_string()),
                        branch,
                        run_id
                    ],
                )?;
                self.get_run(run_id)
            }
            Err(e) => {
                self.finalize_run(run_id, RunStatus::Failed, None, Some(e.to_string()));
                Err(e)
            }
        }
    }

    /// Prepare a run and execute it on a background thread (used by the desktop app).
    pub fn start_run(&self, actor: &Actor, req: DispatchRequest) -> Result<Run> {
        let db_path = self
            .path()
            .map(Path::to_path_buf)
            .ok_or_else(|| Error::validation("dispatch needs a database file"))?;
        let run = self.prepare_run(actor, req)?;
        spawn_run(db_path, run.id)?;
        Ok(run)
    }

    /// Create the goal task and prepare a planning run (nothing is executed yet).
    pub fn prepare_plan(&self, actor: &Actor, req: PlanRequest) -> Result<PlanStarted> {
        user_only(actor, "start planning runs")?;
        let goal = req.goal.trim().to_string();
        if goal.is_empty() {
            return Err(Error::validation("describe the goal to plan"));
        }
        let task = self.create_task(
            actor,
            NewTask {
                title: goal,
                description: req.description.clone(),
                project: req.project.clone(),
                ..Default::default()
            },
        )?;
        let dispatch = DispatchRequest {
            task: task.reference.clone(),
            agent: req.agent,
            worktree: Some(req.worktree.unwrap_or(true)),
            command: req.command,
            purpose: RunPurpose::Plan,
        };
        match self.prepare_run(actor, dispatch) {
            Ok(run) => Ok(PlanStarted { task, run }),
            Err(e) => {
                // Don't leave a goal behind that nobody is planning.
                let _ = self.delete_task(actor, &task.reference);
                Err(e)
            }
        }
    }

    /// Ask an agent to plan a goal in the background: it reads the repository, creates the
    /// steps under the goal and leaves a summary comment (used by the desktop app and voice).
    pub fn plan_with_agent(&self, actor: &Actor, req: PlanRequest) -> Result<PlanStarted> {
        let db_path = self
            .path()
            .map(Path::to_path_buf)
            .ok_or_else(|| Error::validation("dispatch needs a database file"))?;
        let started = self.prepare_plan(actor, req)?;
        spawn_run(db_path, started.run.id)?;
        Ok(started)
    }

    /// Stop a running agent (and everything it started).
    pub fn cancel_run(&self, actor: &Actor, id: i64, force: bool) -> Result<Run> {
        user_only(actor, "cancel runs")?;
        let run = self.get_run(id)?;
        if run.status != RunStatus::Running {
            return Err(Error::Conflict(format!(
                "run #{id} is already {}",
                run.status.as_str()
            )));
        }
        self.conn.execute(
            "UPDATE runs SET status = 'cancelled' WHERE id = ?1 AND status = 'running'",
            [id],
        )?;
        if let Some(pid) = run.pid.and_then(|p| u32::try_from(p).ok()) {
            if let Err(e) = runner::kill_tree(pid, force) {
                // Already gone: nothing left to stop, the runner finalizes the row.
                if runner::pid_alive(pid) {
                    return Err(e);
                }
            }
        }
        self.emit(
            actor,
            "run.cancelled",
            "run",
            Some(id),
            format!("Cancelled {} on {}", run.agent, run.task_ref),
            json!({}),
        )?;
        self.get_run(id)
    }

    /// Mark runs whose process disappeared (app closed, reboot) as interrupted and free their tasks.
    pub fn reconcile_runs(&self) -> Result<usize> {
        let running: Vec<Run> = {
            let mut stmt = self
                .conn
                .prepare(&format!("{RUN_SELECT} WHERE r.status = 'running'"))?;
            let rows = stmt.query_map([], run_from_row)?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut n = 0;
        for run in running {
            let gone = match run.pid.and_then(|p| u32::try_from(p).ok()) {
                Some(pid) => !runner::pid_alive(pid),
                // Not spawned yet: give a starting run a minute before declaring it dead.
                None => (Utc::now() - run.started_at).num_seconds() > 60,
            };
            if gone {
                self.finalize_run(
                    run.id,
                    RunStatus::Interrupted,
                    None,
                    Some("the agent process is gone (Tudoli or the computer was closed)".into()),
                );
                n += 1;
            }
        }
        Ok(n)
    }

    /// Record the outcome of a run and tidy up the task. Never fails the caller.
    pub(crate) fn finalize_run(
        &self,
        id: i64,
        status: RunStatus,
        exit_code: Option<i64>,
        error: Option<String>,
    ) {
        let _ = (|| -> Result<()> {
            let current = self.get_run(id)?;
            let mut error = error;
            // A cancel request wins over whatever the process reported.
            let mut status = if current.status == RunStatus::Cancelled {
                RunStatus::Cancelled
            } else {
                status
            };
            // A planning run that created no steps did not plan anything.
            if current.purpose == RunPurpose::Plan && status == RunStatus::Succeeded {
                let steps: i64 = self.conn.query_row(
                    "SELECT COUNT(*) FROM tasks WHERE parent_id = ?1",
                    [self.resolve_task(&current.task_ref)?],
                    |r| r.get(0),
                )?;
                if steps == 0 {
                    status = RunStatus::Failed;
                    error = Some(
                        "the agent finished but created no steps (a suggest-mode agent's plan waits in the Review inbox)"
                            .into(),
                    );
                }
            }
            self.conn.execute(
                "UPDATE runs SET status = ?1, exit_code = ?2, error = ?3, ended_at = ?4 WHERE id = ?5",
                params![status.as_str(), exit_code, error, ts(Utc::now()), id],
            )?;
            let agent = Actor::Agent(current.agent.clone());
            let task = self.task_by_id(self.resolve_task(&current.task_ref)?)?;
            let tail = std::fs::read_to_string(&current.log_path)
                .map(|t| {
                    let lines: Vec<&str> = t.lines().collect();
                    lines[lines.len().saturating_sub(12)..].join("\n")
                })
                .unwrap_or_default();
            let note = match status {
                RunStatus::Succeeded
                    if current.purpose == RunPurpose::Work
                        && !task.category.is_closed()
                        && task.status.to_lowercase() != "review" =>
                {
                    Some(format!(
                        "Run #{id} ({}) finished without completing this task.",
                        current.agent
                    ))
                }
                RunStatus::Failed => Some(format!(
                    "Run #{id} ({}) failed{}.{}",
                    current.agent,
                    exit_code
                        .map(|c| format!(" with exit code {c}"))
                        .unwrap_or_default(),
                    if tail.is_empty() {
                        String::new()
                    } else {
                        format!("\n\n```\n{tail}\n```")
                    }
                )),
                RunStatus::Cancelled => {
                    Some(format!("Run #{id} ({}) was cancelled.", current.agent))
                }
                RunStatus::Interrupted => {
                    Some(format!("Run #{id} ({}) was interrupted.", current.agent))
                }
                _ => None,
            };
            if let Some(note) = note {
                let _ = self.add_comment(&agent, &task.reference, &note);
            }
            if status != RunStatus::Succeeded
                && task.claimed_by.as_deref() == Some(&agent.to_string())
                && !task.category.is_closed()
            {
                let _ = self.release_task(&agent, &task.reference, false);
            }
            self.emit(
                &agent,
                "run.finished",
                "run",
                Some(id),
                format!(
                    "{} on {} {}",
                    current.agent,
                    current.task_ref,
                    status.as_str()
                ),
                json!({ "status": status.as_str(), "exit_code": exit_code }),
            )?;
            Ok(())
        })();
    }
}

fn spawn_run(db_path: PathBuf, id: i64) -> Result<()> {
    std::thread::Builder::new()
        .name(format!("tudoli-run-{id}"))
        .spawn(move || {
            let _ = execute_run(&db_path, id, &mut |_| {});
        })?;
    Ok(())
}

/// Prompt for a planning run: explore, plan into Tudoli, summarize — never implement.
fn build_plan_prompt(d: &TaskDetail, agent: &str, repo_context: &str, has_repo: bool) -> String {
    let t = &d.task;
    let mut p = format!(
        "You are the agent `{agent}`. Your job is to PLAN a goal for the user's Tudoli task list — not to implement it.\n\n# Goal {}: {}\n\n",
        t.reference, t.title
    );
    if !t.description.trim().is_empty() {
        p.push_str(&format!("{}\n\n", t.description.trim()));
    }
    p.push_str(&format!(
        "## What to do\n\
1. {explore}\n\
2. Break the goal into concrete steps (usually 3-12). Each step must be {unit} and have a clear definition of done in its description.\n\
3. Use `depends_on` (zero-based indexes of steps that must finish first) only where order really matters, so independent steps can run in parallel.\n\
4. Put the plan into Tudoli with ONE command, JSON on standard input:\n\n\
```\ntudoli plan --into {r} --assign agent --file - <<'JSON'\n{{\"steps\": [\n  {{\"title\": \"Short imperative title\", \"description\": \"What to do and how we know it is done\", \"depends_on\": [], \"priority\": \"medium\", \"estimate_min\": 60}},\n  {{\"title\": \"Next step\", \"description\": \"…\", \"depends_on\": [0]}}\n]}}\nJSON\n```\n\
   (If your shell has no heredocs, write the JSON to a file and use `--file plan.json`.)\n\
5. Then leave a short summary for the user: `tudoli comment {r} \"…\"` — the approach, the order, the main risks or open questions (3-6 sentences, plain text).\n\
Do not run `tudoli done` and do not create the plan twice. If a command answers `pending_review`, the plan waits for the user's approval — do not retry. `TUDOLI_AGENT` is set and `tudoli` is on your PATH.\n\n\
## Repository overview\n{repo_context}\n",
        r = t.reference,
        unit = if has_repo {
            "doable in one working session by a developer or an AI coding agent; name the files or modules involved"
        } else {
            "one concrete real-life action that fits in a single sitting"
        },
        explore = if has_repo {
            "Explore the repository you are in (structure and key documents are below; open the files that matter). Do NOT modify any file."
        } else {
            "Think through the goal; there is no repository and nothing to modify. Do not ask questions — make sensible assumptions and mention them in your note."
        }
    ));
    p
}

fn build_prompt(d: &TaskDetail, agent: &str) -> String {
    let t = &d.task;
    let mut p = format!(
        "You are the agent `{agent}`, working on a task from the user's Tudoli task list.\n\n# {} — {}\n\n",
        t.reference, t.title
    );
    p.push_str(&format!(
        "Status: {} · Priority: {}",
        t.status,
        t.priority.as_str()
    ));
    if let Some(due) = t.due_at {
        p.push_str(&format!(" · Due: {}", due.format("%Y-%m-%d")));
    }
    p.push_str("\n\n");
    if !t.description.trim().is_empty() {
        p.push_str(&format!("## Description\n{}\n\n", t.description.trim()));
    }
    if !d.subtasks.is_empty() {
        p.push_str("## Subtasks\n");
        for s in &d.subtasks {
            let mark = if s.category.is_closed() { "x" } else { " " };
            p.push_str(&format!("- [{mark}] {} {}\n", s.reference, s.title));
        }
        p.push('\n');
    }
    if !d.blockers.is_empty() {
        p.push_str("## Depends on\n");
        for b in &d.blockers {
            p.push_str(&format!("- {} {} ({})\n", b.reference, b.title, b.status));
        }
        p.push('\n');
    }
    if !t.links.is_empty() {
        p.push_str(&format!("## Links\n{}\n\n", t.links.join("\n")));
    }
    if !d.comments.is_empty() {
        p.push_str("## Earlier comments\n");
        for c in d
            .comments
            .iter()
            .rev()
            .take(10)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            p.push_str(&format!(
                "- {}: {}\n",
                c.author,
                c.body.replace('\n', "\n  ")
            ));
        }
        p.push('\n');
    }
    p.push_str(&format!(
        "## How to work\n\
You are running inside the project's repository (an isolated git worktree when a branch is checked out). \
The task is already claimed for you. Use the `tudoli` command (it is on your PATH; `TUDOLI_AGENT` is set) to report:\n\
- `tudoli comment {r} \"what you did / found / are blocked on\"` — keep the user informed\n\
- commit your changes on the current branch with a clear message\n\
- when finished: `tudoli done {r}` (your autonomy level may turn this into a review request — that is expected; do not retry)\n\
- if you cannot finish: comment why and run `tudoli release {r}`\n\
Do not delete tasks. If a command answers `pending_review`, your change waits for the user's approval; do not retry it.\n",
        r = t.reference
    ));
    p
}

/// Run an already prepared run to completion, streaming output to its log file and `on_line`.
/// Opens its own database connection, so it can run on any thread or in the CLI.
pub fn execute_run(db_path: &Path, run_id: i64, on_line: &mut dyn FnMut(&str)) -> Result<Run> {
    let t = Tudoli::open(db_path)?;
    let run = t.get_run(run_id)?;
    if run.status != RunStatus::Running {
        return Err(Error::Conflict(format!(
            "run #{run_id} is {}",
            run.status.as_str()
        )));
    }
    let log_path = PathBuf::from(&run.log_path);
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let mut emit = |line: &str, log: &mut std::fs::File| {
        let _ = writeln!(log, "{line}");
        let _ = log.flush();
        on_line(line);
    };

    let fail = |t: &Tudoli,
                log: &mut std::fs::File,
                msg: String,
                emit: &mut dyn FnMut(&str, &mut std::fs::File)|
     -> Result<Run> {
        emit(&format!("[tudoli] {msg}"), log);
        t.finalize_run(run_id, RunStatus::Failed, None, Some(msg));
        t.get_run(run_id)
    };

    let template = run.command.clone();
    let prompt = std::fs::read_to_string(prompt_path(&run.log_path)).unwrap_or_default();
    let cwd = PathBuf::from(&run.cwd);
    let prompt_file = prompt_path(&run.log_path);
    let args = match runner::split_command(&template) {
        Ok(a) => runner::fill_placeholders(&a, &prompt, &prompt_file, &run.task_ref, &cwd),
        Err(e) => return fail(&t, &mut log, e.to_string(), &mut emit),
    };
    let dirs = tool_dirs();
    let Some(program) = runner::resolve_program(&args[0], &dirs, None) else {
        return fail(
            &t,
            &mut log,
            format!("'{}' was not found on PATH", args[0]),
            &mut emit,
        );
    };
    let mode = runner::prompt_mode(&template);
    let project_key = run
        .task_ref
        .rsplit_once('-')
        .map(|(k, _)| k.to_string())
        .unwrap_or_default();

    let path_var: OsString = std::env::join_paths(dirs.iter().cloned().chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default());

    let mut cmd = runner::command(&program);
    cmd.args(&args[1..])
        .current_dir(&cwd)
        .env("PATH", path_var)
        .env("TUDOLI_AGENT", &run.agent)
        .env("TUDOLI_DB", db_path)
        .env("TUDOLI_PROJECT", &project_key)
        .env("TUDOLI_OUTPUT", "json")
        .env("TUDOLI_RUN_ID", run_id.to_string())
        .stdin(if mode == PromptMode::Stdin {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    runner::isolate_process_group(&mut cmd);

    emit(
        &format!("[tudoli] $ {template}   (cwd: {})", cwd.display()),
        &mut log,
    );
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return fail(
                &t,
                &mut log,
                format!("could not start the agent: {e}"),
                &mut emit,
            )
        }
    };
    t.conn.execute(
        "UPDATE runs SET pid = ?1 WHERE id = ?2",
        params![child.id() as i64, run_id],
    )?;
    // Cancelled while starting up?
    if t.get_run(run_id)?.status == RunStatus::Cancelled {
        let _ = runner::kill_tree(child.id(), true);
    }

    if mode == PromptMode::Stdin {
        if let Some(mut stdin) = child.stdin.take() {
            let prompt = prompt.clone();
            std::thread::spawn(move || {
                let _ = stdin.write_all(prompt.as_bytes());
            });
        }
    }

    let (tx, rx) = mpsc::channel::<String>();
    let mut readers = Vec::new();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    ];
    for stream in streams.into_iter().flatten() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf)
                            .trim_end_matches(['\r', '\n'])
                            .to_string();
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                }
            }
        }));
    }
    drop(tx);
    for line in rx {
        emit(&line, &mut log);
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child.wait()?;
    let code = status.code().map(i64::from);
    let outcome = if status.success() {
        RunStatus::Succeeded
    } else {
        RunStatus::Failed
    };
    emit(&format!("[tudoli] finished: {status}"), &mut log);
    t.finalize_run(run_id, outcome, code, None);
    t.get_run(run_id)
}
