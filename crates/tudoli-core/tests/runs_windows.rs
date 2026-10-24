//! Windows twins of tests/runs.rs: agents are `cmd /C ...` one-liners instead of `sh -c`.
//! They cover PATHEXT lookup, git worktrees on Windows paths, `taskkill /T /F` and `tasklist`.
#![cfg(windows)]

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use tudoli_core::*;

struct Env {
    _dir: tempfile::TempDir,
    db: std::path::PathBuf,
    t: Tudoli,
}

fn git(repo: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "user.name=Test", "-c", "user.email=t@example.com"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?} failed");
}

fn setup() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    std::fs::write(repo.join("README.md"), "hi").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let db = dir.path().join("data").join("t.db");
    let t = Tudoli::open(&db).unwrap();
    t.create_project(
        &Actor::User,
        NewProject {
            name: "Repo".into(),
            key: Some("RP".into()),
            repo_path: Some(repo.display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    Env { _dir: dir, db, t }
}

fn task(e: &Env, title: &str) -> Task {
    e.t.create_task(
        &Actor::User,
        NewTask {
            title: title.into(),
            project: Some("RP".into()),
            ..Default::default()
        },
    )
    .unwrap()
}

fn req(task: &Task, command: &str) -> DispatchRequest {
    DispatchRequest {
        task: task.reference.clone(),
        agent: "bot".into(),
        worktree: Some(true),
        command: Some(command.into()),
        ..Default::default()
    }
}

fn wait_for(mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out");
}

#[test]
fn successful_run_in_a_worktree() {
    let e = setup();
    let t = task(&e, "Add feature");
    let run =
        e.t.prepare_run(
            &Actor::User,
            req(
                &t,
                r#"cmd /C "echo agent=%TUDOLI_AGENT% project=%TUDOLI_PROJECT% & cd""#,
            ),
        )
        .unwrap();
    assert_eq!(run.branch.as_deref(), Some("tudoli/RP-1"));
    let wt = Path::new(run.worktree.as_deref().unwrap());
    assert!(
        wt.join("README.md").exists(),
        "worktree has the repo files: {}",
        wt.display()
    );

    let mut lines = Vec::new();
    let done = execute_run(&e.db, run.id, &mut |l| lines.push(l.to_string())).unwrap();
    let out = lines.join("\n");
    assert_eq!(done.status, RunStatus::Succeeded, "{out}");
    assert!(out.contains("agent=bot project=RP"), "{out}");
    assert!(
        out.contains("RP-1"),
        "ran inside the worktree directory: {out}"
    );
    let detail = e.t.get_task(&Actor::User, &t.reference).unwrap();
    assert!(detail.comments.iter().any(|c| c.author == "agent:bot"));
}

#[test]
fn prompt_via_stdin_and_failures() {
    let e = setup();
    let t = task(&e, "Prompted");
    // findstr echoes its standard input: the prompt must arrive there
    let run =
        e.t.prepare_run(&Actor::User, req(&t, r#"findstr "^""#))
            .unwrap();
    let mut out = String::new();
    let done = execute_run(&e.db, run.id, &mut |l| out.push_str(&format!("{l}\n"))).unwrap();
    assert_eq!(done.status, RunStatus::Succeeded, "{out}");
    assert!(out.contains("You are the agent `bot`"), "{out}");

    let run =
        e.t.prepare_run(&Actor::User, req(&t, r#"cmd /C "echo boom & exit 3""#))
            .unwrap();
    let done = execute_run(&e.db, run.id, &mut |_| {}).unwrap();
    assert_eq!(done.status, RunStatus::Failed);
    assert_eq!(done.exit_code, Some(3));
    let detail = e.t.get_task(&Actor::User, &t.reference).unwrap();
    assert!(
        detail.task.claimed_by.is_none(),
        "claim released after a failure"
    );
    assert!(detail.comments.last().unwrap().body.contains("exit code 3"));
}

#[test]
fn cancelling_kills_the_process_tree() {
    let e = setup();
    let t = task(&e, "Long job");
    let run =
        e.t.start_run(
            &Actor::User,
            req(&t, r#"cmd /C "ping -n 60 127.0.0.1 > nul""#),
        )
        .unwrap();
    wait_for(|| e.t.get_run(run.id).unwrap().pid.is_some());
    let pid = e.t.get_run(run.id).unwrap().pid.unwrap() as u32;
    assert!(runner::pid_alive(pid));

    let cancelled = e.t.cancel_run(&Actor::User, run.id, false).unwrap();
    assert_eq!(cancelled.status, RunStatus::Cancelled);
    wait_for(|| e.t.get_run(run.id).unwrap().ended_at.is_some());
    assert_eq!(e.t.get_run(run.id).unwrap().status, RunStatus::Cancelled);
    wait_for(|| !runner::pid_alive(pid));
    wait_for(|| {
        e.t.get_task(&Actor::User, &t.reference)
            .unwrap()
            .task
            .claimed_by
            .is_none()
    });
}

#[test]
fn lost_runs_are_interrupted() {
    let e = setup();
    let t = task(&e, "Orphan");
    let run =
        e.t.prepare_run(&Actor::User, req(&t, "cmd /C exit 0"))
            .unwrap();
    e.t.conn()
        .execute("UPDATE runs SET pid = 999999 WHERE id = ?1", [run.id])
        .unwrap();
    assert_eq!(e.t.reconcile_runs().unwrap(), 1);
    assert_eq!(e.t.get_run(run.id).unwrap().status, RunStatus::Interrupted);
}
