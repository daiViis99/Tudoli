use std::io::Write;
use std::process::{Command, Stdio};

use assert_cmd::cargo::CommandCargoExt;
use serde_json::{json, Value};

struct Env {
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("repo/.git")).unwrap();
        Env { dir }
    }

    fn cmd(&self, agent: Option<&str>) -> Command {
        let mut c = Command::cargo_bin("tudoli").unwrap();
        c.current_dir(self.dir.path().join("repo"))
            .env("TUDOLI_DB", self.dir.path().join("t.db"))
            .env_remove("TUDOLI_AGENT")
            .env_remove("TUDOLI_PROJECT")
            .env_remove("TUDOLI_OUTPUT")
            .env_remove("TUDOLI_JSON");
        if let Some(a) = agent {
            c.env("TUDOLI_AGENT", a);
        }
        c
    }

    /// Run with --json and parse stdout; returns (exit code, json).
    fn json(&self, agent: Option<&str>, args: &[&str]) -> (i32, Value) {
        let out = self.cmd(agent).arg("--json").args(args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let value = serde_json::from_str(&text).unwrap_or_else(|e| {
            panic!(
                "bad json from {args:?}: {e}\n{text}\nstderr: {}",
                String::from_utf8_lossy(&out.stderr)
            )
        });
        (out.status.code().unwrap_or(-1), value)
    }

    fn ok(&self, agent: Option<&str>, args: &[&str]) -> Value {
        let (code, v) = self.json(agent, args);
        assert_eq!(code, 0, "{args:?} failed: {v}");
        v
    }
}

#[test]
fn full_agent_workflow() {
    let env = Env::new();
    let p = env.ok(None, &["init", "--key", "APP", "--name", "My App"]);
    assert_eq!(p["key"], "APP");
    env.ok(None, &["agent", "autonomy", "claude", "autonomous"]);

    // tasks default to the repository's project
    let t = env.ok(None, &["add", "Fix login #auth !high @tomorrow 9:00"]);
    assert_eq!(t["ref"], "APP-1");
    assert_eq!(t["tags"], json!(["auth"]));
    assert_eq!(t["priority"], "high");
    assert_eq!(t["due_all_day"], false);

    let raw = env.ok(None, &["add", "--raw", "Literal #not-a-tag"]);
    assert_eq!(raw["title"], "Literal #not-a-tag");

    let queued = env.ok(
        None,
        &[
            "add",
            "Refactor storage",
            "--assign",
            "agent",
            "-p",
            "urgent",
        ],
    );
    assert_eq!(queued["assignee"], "agent:*");
    env.ok(None, &["add", "Write tests", "--parent", "APP-3"]);

    let list = env.ok(None, &["list"]);
    assert_eq!(list.as_array().unwrap().len(), 4);
    let filtered = env.ok(None, &["list", "--tag", "auth"]);
    assert_eq!(filtered.as_array().unwrap().len(), 1);

    // agent picks up work
    let claimed = env.ok(Some("claude"), &["next", "--claim"]);
    assert_eq!(claimed["ref"], "APP-3");
    assert_eq!(claimed["claimed_by"], "agent:claude");
    assert_eq!(claimed["category"], "in_progress");
    env.ok(Some("claude"), &["comment", "APP-3", "Halfway", "there"]);
    let edited = env.ok(
        Some("claude"),
        &[
            "edit",
            "APP-3",
            "--status",
            "Review",
            "--tag",
            "+needs-review",
            "--append",
            "Notes from agent",
        ],
    );
    assert_eq!(edited["status"], "Review");
    assert_eq!(edited["tags"], json!(["needs-review"]));
    assert_eq!(edited["description"], "Notes from agent");
    let done = env.ok(Some("claude"), &["done", "APP-3"]);
    assert_eq!(done[0]["task"]["category"], "done");

    // default policy forbids deleting
    let (code, err) = env.json(Some("claude"), &["rm", "APP-1"]);
    assert_eq!(code, 3);
    assert_eq!(err["error"]["code"], "permission_denied");

    // the user grants it
    env.ok(None, &["agent", "allow", "claude", "delete"]);
    env.ok(Some("claude"), &["rm", "APP-2"]);
    let agents = env.ok(None, &["agent", "list"]);
    assert_eq!(agents[0]["name"], "claude");
    assert_eq!(agents[0]["custom"], true);

    // read-only agent
    env.ok(None, &["agent", "deny", "reader", "all"]);
    env.ok(None, &["agent", "allow", "reader", "read"]);
    env.ok(Some("reader"), &["list"]);
    let (code, _) = env.json(Some("reader"), &["add", "nope"]);
    assert_eq!(code, 3);

    let log = env.ok(None, &["log", "--actor", "agent:claude"]);
    assert!(log
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["action"] == "task.completed"));
    let detail = env.ok(None, &["show", "APP-3"]);
    assert_eq!(detail["comments"][0]["body"], "Halfway there");
    assert_eq!(detail["comments"][0]["author"], "agent:claude");
}

#[test]
fn scheduling_recurrence_and_errors() {
    let env = Env::new();
    let t = env.ok(
        None,
        &[
            "add",
            "Standup",
            "--repeat",
            "weekdays",
            "--due",
            "tomorrow 9:30",
        ],
    );
    assert_eq!(t["recurrence"], "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
    let r = env.ok(
        None,
        &[
            "schedule",
            "INBOX-1",
            "--start",
            "tomorrow 14:00",
            "--duration",
            "45",
            "--remind",
            "tomorrow 13:50",
        ],
    );
    assert!(r["task"]["scheduled_end"].is_string());
    assert!(r["reminder"]["id"].is_number());
    let done = env.ok(None, &["done", "INBOX-1"]);
    assert_eq!(done[0]["next"]["ref"], "INBOX-2");
    let agenda = env.ok(None, &["agenda", "--days", "14"]);
    assert!(!agenda.as_array().unwrap().is_empty());

    let (code, err) = env.json(None, &["show", "INBOX-99"]);
    assert_eq!(code, 2);
    assert_eq!(err["error"]["code"], "not_found");
    let (code, _) = env.json(None, &["add", "x", "--due", "someday"]);
    assert_eq!(code, 4);
    let (code, _) = env.json(Some("claude"), &["claim", "INBOX-2"]);
    assert_eq!(code, 0);
    let (code, err) = env.json(Some("codex"), &["claim", "INBOX-2"]);
    assert_eq!(code, 5, "{err}");

    // raw API access
    let info = env.ok(
        None,
        &["api", "describe_recurrence", r#"{"rule":"every 2 weeks"}"#],
    );
    assert_eq!(info["text"], "every 2 weeks");

    // human output works too
    let out = env.cmd(None).args(["list", "-A"]).output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Standup"));
    let instructions = env.cmd(None).arg("instructions").output().unwrap();
    assert!(String::from_utf8_lossy(&instructions.stdout).contains("tudoli next --claim"));
}

#[test]
fn mcp_round_trip() {
    let env = Env::new();
    env.ok(None, &["init", "--key", "MCP"]);
    let mut child = env
        .cmd(None)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Test Agent","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"create_task","arguments":{"title":"From MCP","tags":["x"],"assignee":"agent:*"}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"claim_next_task","arguments":{}}}),
        json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"delete_task","arguments":{"ref":"MCP-1"}}}),
        json!({"jsonrpc":"2.0","id":6,"method":"bogus"}),
    ];
    {
        let stdin = child.stdin.as_mut().unwrap();
        for m in &messages {
            writeln!(stdin, "{m}").unwrap();
        }
    }
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    let responses: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(responses.len(), 6, "notifications get no response");
    assert_eq!(responses[0]["result"]["protocolVersion"], "2025-06-18");
    assert!(responses[1]["result"]["tools"].as_array().unwrap().len() > 15);
    let created = &responses[2]["result"]["structuredContent"];
    assert_eq!(created["ref"], "MCP-1", "defaults to the repo project");
    assert_eq!(created["created_by"], "agent:test-agent");
    assert_eq!(
        responses[3]["result"]["structuredContent"]["claimed_by"],
        "agent:test-agent"
    );
    assert_eq!(responses[4]["result"]["isError"], true);
    assert_eq!(responses[5]["error"]["code"], -32601);

    let list = env.ok(None, &["list"]);
    assert_eq!(list[0]["title"], "From MCP");
}

#[test]
fn plans_and_dependencies() {
    let env = Env::new();
    env.ok(None, &["init", "--key", "PL"]);
    env.ok(None, &["agent", "autonomy", "claude", "autonomous"]);
    let plan = env.ok(
        None,
        &[
            "plan",
            "Ship feature",
            "-s",
            "Design",
            "-s",
            "Build <- 1",
            "-s",
            "Test <- 2",
            "--assign",
            "agent",
        ],
    );
    assert_eq!(plan["goal"]["ref"], "PL-1");
    assert_eq!(plan["steps"][2]["blocked_by"][0], "PL-3");
    assert_eq!(plan["steps"][0]["assignee"], "agent:*");

    // only the first step is claimable
    let first = env.ok(Some("claude"), &["next", "--claim"]);
    assert_eq!(first["ref"], "PL-2");
    let (code, err) = env.json(Some("claude"), &["claim", "PL-3"]);
    assert_eq!(code, 5, "{err}");
    env.ok(Some("claude"), &["done", "PL-2"]);
    let second = env.ok(Some("claude"), &["next", "--claim"]);
    assert_eq!(second["ref"], "PL-3");

    // manual dependency management and cycle detection
    env.ok(None, &["add", "Extra", "--blocked-by", "PL-4"]);
    let (code, _) = env.json(None, &["dep", "add", "PL-4", "PL-5"]);
    assert_eq!(code, 4, "cycle must be rejected");
    let blocked = env.ok(None, &["list", "--blocked"]);
    assert_eq!(blocked.as_array().unwrap().len(), 2);
    let ready = env.ok(None, &["list", "--ready", "--flat"]);
    assert!(ready
        .as_array()
        .unwrap()
        .iter()
        .all(|t| t["blocked"] == false));
    env.ok(None, &["edit", "PL-5", "--unblock", "PL-4"]);

    // JSON plan from stdin
    let mut child = env
        .cmd(None)
        .args(["--json", "plan", "--file", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    write!(
        child.stdin.as_mut().unwrap(),
        "{}",
        json!({ "goal": "From JSON", "steps": [{ "title": "a" }, { "title": "b", "depends_on": [0] }] })
    )
    .unwrap();
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["steps"][1]["blocked"], true);
}

#[test]
fn review_inbox_workflow() {
    let env = Env::new();
    env.ok(None, &["init", "--key", "RV"]);
    env.ok(None, &["add", "Ship it"]);

    // default agents are in review mode: done only requests a review
    env.ok(Some("claude"), &["claim", "RV-1"]);
    let done = env.ok(Some("claude"), &["done", "RV-1"]);
    assert_eq!(done[0]["review_requested"], true);
    assert_eq!(done[0]["task"]["status"], "Review");
    let pending = env.ok(None, &["review", "list"]);
    assert_eq!(pending[0]["kind"], "review");
    let id = pending[0]["id"].as_i64().unwrap().to_string();

    // agents cannot approve (exit code 3)
    let (code, _) = env.json(Some("claude"), &["review", "approve", &id]);
    assert_eq!(code, 3);
    env.ok(None, &["review", "approve", &id]);
    assert_eq!(env.ok(None, &["show", "RV-1"])["category"], "done");

    // suggest mode: edits become proposals, answered with success
    env.ok(None, &["agent", "autonomy", "claude", "suggest"]);
    let (code, res) = env.json(Some("claude"), &["add", "Idea from agent", "--raw"]);
    assert_eq!(code, 0, "{res}");
    assert_eq!(res["pending_review"], true);
    assert_eq!(
        env.ok(None, &["list", "--flat"]).as_array().unwrap().len(),
        0
    );
    let res = env.ok(Some("claude"), &["edit", "RV-1", "--title", "Renamed"]);
    assert_eq!(res["pending_review"], true);

    let pending = env.ok(None, &["review", "list"]);
    assert_eq!(pending.as_array().unwrap().len(), 2);
    env.ok(
        None,
        &[
            "review",
            "reject",
            &pending
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["summary"].as_str().unwrap().starts_with("Update"))
                .unwrap()["id"]
                .to_string(),
            "-m",
            "not now",
        ],
    );
    env.ok(None, &["review", "approve", "all"]);
    let tasks = env.ok(None, &["list", "-a", "--flat"]);
    assert!(tasks
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["title"] == "Idea from agent"));
    // the rejected rename was not applied
    assert_eq!(env.ok(None, &["show", "RV-1"])["title"], "Ship it");
    let agents = env.ok(None, &["agent", "list"]);
    assert_eq!(agents[0]["policy"]["autonomy"], "suggest");

    // structural commands are gated as well
    let other = env.dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let other = other.display().to_string();
    for args in [
        vec!["project", "archive", "RV"],
        vec!["project", "edit", "RV", "--name", "Renamed"],
        vec!["field", "add", "Points", "--kind", "number"],
        vec!["init", "--key", "ZZ", "--path", other.as_str()],
    ] {
        let res = env.ok(Some("claude"), &args);
        assert_eq!(res["pending_review"], true, "{args:?}: {res}");
    }
    assert_eq!(
        env.ok(None, &["project", "list"]).as_array().unwrap().len(),
        2,
        "no project was added or archived"
    );
    assert!(env
        .ok(None, &["field", "list"])
        .as_array()
        .unwrap()
        .is_empty());
}

#[cfg(unix)]
#[test]
fn dispatch_runs_an_agent_in_a_worktree() {
    let env = Env::new();
    // a real git repository (Env::new only creates an empty .git folder)
    let repo = env.dir.path().join("realrepo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=T", "-c", "user.email=t@e.com"])
            .args(args)
            .status()
            .unwrap()
            .success());
    };
    git(&["init", "-q"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);
    let script = env.dir.path().join("agent.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\necho \"hello from $TUDOLI_AGENT\"\ntudoli comment \"$1\" \"made the change\" && tudoli done \"$1\"\n",
    )
    .unwrap();

    let run_in_repo = |args: &[&str]| {
        let out = env
            .cmd(None)
            .current_dir(&repo)
            .arg("--json")
            .args(args)
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).to_string(),
        )
    };
    let (code, _) = run_in_repo(&["init", "--key", "DX"]);
    assert_eq!(code, 0);
    let (code, _) = run_in_repo(&["add", "Implement the thing"]);
    assert_eq!(code, 0);

    let cmd = format!("sh {} {{ref}}", script.display());
    let (code, out) = run_in_repo(&["dispatch", "DX-1", "--with", "worker", "--command", &cmd]);
    assert_eq!(code, 0, "{out}");
    let run: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(run["status"], "succeeded");
    assert_eq!(run["branch"], "tudoli/DX-1");
    assert!(std::path::Path::new(run["worktree"].as_str().unwrap())
        .join("a.txt")
        .exists());

    // the agent used the CLI from its worktree: comment + done (review mode → Review)
    let (_, out) = run_in_repo(&["show", "DX-1"]);
    let task: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(task["status"], "Review");
    assert_eq!(task["comments"][0]["author"], "agent:worker");
    assert_eq!(task["claimed_by"], "agent:worker");
    let (_, out) = run_in_repo(&["runs", "log", &run["id"].to_string()]);
    assert!(out.contains("hello from worker"), "{out}");
    let (_, out) = run_in_repo(&["review", "list"]);
    assert!(out.contains("review requested"), "{out}");

    // agents cannot dispatch other agents
    let out = env
        .cmd(Some("worker"))
        .current_dir(&repo)
        .args(["--json", "dispatch", "DX-1"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
}

#[cfg(unix)]
#[test]
fn an_agent_plans_a_goal_after_reading_the_repository() {
    let env = Env::new();
    let repo = env.dir.path().join("planrepo");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=T", "-c", "user.email=t@e.com"])
            .args(args)
            .status()
            .unwrap()
            .success());
    };
    git(&["init", "-q"]);
    std::fs::write(repo.join("README.md"), "# Planrepo\nA tiny web service.\n").unwrap();
    std::fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);
    // the fake agent records the prompt it received, then plans and summarizes like a real one
    let script = env.dir.path().join("planner.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\ncat > prompt.txt\ncp prompt.txt \"$TUDOLI_DB.prompt\"\n\
         tudoli plan --into \"$1\" --assign agent --file - <<'JSON'\n\
         {\"steps\":[{\"title\":\"Add the endpoint\",\"description\":\"src/main.rs\"},\
         {\"title\":\"Write tests\",\"depends_on\":[0]}]}\nJSON\n\
         tudoli comment \"$1\" \"Two steps: endpoint, then tests.\"\n",
    )
    .unwrap();

    let in_repo = |args: &[&str]| {
        let out = env
            .cmd(None)
            .current_dir(&repo)
            .arg("--json")
            .args(args)
            .output()
            .unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).to_string(),
        )
    };
    assert_eq!(in_repo(&["init", "--key", "PL"]).0, 0);

    // the app can read the repository folder of the project
    let (code, out) = in_repo(&["api", "get_repo_context", r#"{"project":"PL"}"#]);
    assert_eq!(code, 0, "{out}");
    let ctx: Value = serde_json::from_str(&out).unwrap();
    assert!(ctx.to_string().contains("Planrepo"), "{ctx}");

    let cmd = format!("sh {} {{ref}}", script.display());
    let (code, out) = in_repo(&[
        "plan",
        "Add a health endpoint",
        "--with",
        "planner",
        "--command",
        &cmd,
    ]);
    assert_eq!(code, 0, "{out}");
    let (_, out) = in_repo(&["show", "PL-1"]);
    let goal: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(goal["subtasks"].as_array().unwrap().len(), 2, "{goal}");
    assert_eq!(goal["comments"][0]["author"], "agent:planner");
    let (_, out) = in_repo(&["show", "PL-3"]);
    let step: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(step["blocked"], true);
    let prompt = std::fs::read_to_string(env.dir.path().join("t.db.prompt")).unwrap();
    assert!(
        prompt.contains("PLAN a goal") && prompt.contains("Planrepo"),
        "{prompt}"
    );
    assert!(prompt.contains("src/main.rs"), "repo files are listed");
}

#[cfg(unix)]
#[test]
fn an_agent_can_plan_a_personal_project_without_a_repository() {
    let env = Env::new();
    let script = env.dir.path().join("planner.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\ncat > \"$TUDOLI_DB.prompt\"\n\
         tudoli plan --into \"$1\" --file - <<'JSON'\n\
         {\"steps\":[{\"title\":\"Pick dates\"},{\"title\":\"Book flights\",\"depends_on\":[0]}]}\nJSON\n\
         tudoli comment \"$1\" \"Dates first.\"\n",
    )
    .unwrap();
    let ok = |args: &[&str]| {
        let out = env.cmd(None).arg("--json").args(args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap_or(Value::Null)
    };
    let p = ok(&[
        "project",
        "add",
        "Rome trip",
        "--key",
        "ROME",
        "--template",
        "travel",
    ]);
    assert_eq!(p["kind"], "travel");
    let cmd = format!("sh {} {{ref}}", script.display());
    ok(&[
        "--project",
        "ROME",
        "plan",
        "Plan the trip",
        "--with",
        "planner",
        "--command",
        &cmd,
    ]);
    let goal = ok(&["show", "ROME-4"]);
    assert_eq!(goal["subtasks"].as_array().unwrap().len(), 2, "{goal}");
    let prompt = std::fs::read_to_string(env.dir.path().join("t.db.prompt")).unwrap();
    assert!(prompt.contains("no repository"), "{prompt}");
}

#[test]
fn day_proposes_blocks_and_apply_schedules_them() {
    let env = Env::new();
    env.ok(None, &["add", "Write report @tomorrow !high"]);
    env.ok(None, &["add", "Email Anna @tomorrow"]);
    let plan = env.ok(None, &["day", "tomorrow"]);
    assert_eq!(plan["blocks"].as_array().unwrap().len(), 2, "{plan}");
    assert_eq!(plan["blocks"][0]["title"], "Write report");
    let res = env.ok(None, &["day", "tomorrow", "--apply"]);
    assert_eq!(res["scheduled"].as_array().unwrap().len(), 2);
    let task = env.ok(None, &["show", "INBOX-1"]);
    assert!(task["scheduled_start"].is_string(), "{task}");
    // habits through the same CLI
    env.ok(None, &["habit", "add", "Read", "--times", "3"]);
    let list = env.ok(None, &["habit", "ls"]);
    assert_eq!(list[0]["name"], "Read");
    let done = env.ok(None, &["habit", "check", "read"]);
    assert_eq!(done["done_today"], true);
}
