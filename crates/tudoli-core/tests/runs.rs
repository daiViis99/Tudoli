#![cfg(unix)]

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use tudoli_core::*;

struct Env {
    _dir: tempfile::TempDir,
    db: std::path::PathBuf,
    repo: std::path::PathBuf,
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
    Env {
        _dir: dir,
        db,
        repo,
        t,
    }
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
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out");
}

#[test]
fn successful_run_streams_output_and_uses_a_worktree() {
    let e = setup();
    let t = task(&e, "Add feature");
    let run = e.t.prepare_run(&Actor::User, req(&t, r#"sh -c "echo agent=$TUDOLI_AGENT project=$TUDOLI_PROJECT run=$TUDOLI_RUN_ID; echo oops >&2; pwd""#)).unwrap();
    assert_eq!(run.status, RunStatus::Running);
    assert_eq!(run.branch.as_deref(), Some("tudoli/RP-1"));
    let wt = Path::new(run.worktree.as_deref().unwrap());
    assert!(wt.join("README.md").exists(), "worktree has the repo files");
    assert_ne!(wt, e.repo.as_path());

    // the task is claimed for the agent before it starts
    let claimed = e.t.get_task(&Actor::User, &t.reference).unwrap().task;
    assert_eq!(claimed.claimed_by.as_deref(), Some("agent:bot"));

    let mut lines = Vec::new();
    let done = execute_run(&e.db, run.id, &mut |l| lines.push(l.to_string())).unwrap();
    assert_eq!(done.status, RunStatus::Succeeded);
    assert_eq!(done.exit_code, Some(0));
    let joined = lines.join("\n");
    assert!(
        joined.contains(&format!("agent=bot project=RP run={}", run.id)),
        "{joined}"
    );
    assert!(joined.contains("oops"), "stderr is captured too");
    assert!(
        joined.contains(&wt.file_name().unwrap().to_string_lossy().to_string()),
        "ran inside the worktree: {joined}"
    );
    let log = e.t.run_log(&Actor::User, run.id, 50).unwrap();
    assert!(log.contains("agent=bot"));

    // finished without completing → the agent's task gets a note
    let detail = e.t.get_task(&Actor::User, &t.reference).unwrap();
    assert!(detail
        .comments
        .iter()
        .any(|c| c.author == "agent:bot" && c.body.contains("finished without completing")));
    let runs = e.t.list_runs(&Actor::User, &RunFilter::default()).unwrap();
    assert_eq!(runs[0].task_ref, "RP-1");

    // a second run for the same task reuses the worktree and branch
    let again =
        e.t.prepare_run(&Actor::User, req(&t, "sh -c true"))
            .unwrap();
    assert_eq!(again.worktree, run.worktree);
}

#[test]
fn failed_runs_report_and_release_the_task() {
    let e = setup();
    let t = task(&e, "Will fail");
    let run =
        e.t.prepare_run(&Actor::User, req(&t, r#"sh -c "echo boom; exit 3""#))
            .unwrap();
    let done = execute_run(&e.db, run.id, &mut |_| {}).unwrap();
    assert_eq!(done.status, RunStatus::Failed);
    assert_eq!(done.exit_code, Some(3));
    let detail = e.t.get_task(&Actor::User, &t.reference).unwrap();
    assert!(detail.task.claimed_by.is_none(), "claim released");
    let note = detail.comments.last().unwrap();
    assert!(
        note.body.contains("exit code 3") && note.body.contains("boom"),
        "{}",
        note.body
    );

    // a program that cannot be started is rejected before anything is claimed
    let other = task(&e, "No such program");
    let err =
        e.t.prepare_run(&Actor::User, req(&other, "definitely-not-a-real-agent-xyz"))
            .unwrap_err();
    assert!(matches!(err, Error::NotFound(_)));
    assert!(e
        .t
        .get_task(&Actor::User, &other.reference)
        .unwrap()
        .task
        .claimed_by
        .is_none());
}

#[test]
fn prompt_reaches_the_agent_via_stdin_file_or_argument() {
    let e = setup();
    let t = task(&e, "Prompted");
    for (cmd, needle) in [
        (r#"sh -c "head -n 1""#, "You are the agent `bot`"),
        (
            r#"sh -c 'head -n 1 "$1"' sh {prompt_file}"#,
            "You are the agent `bot`",
        ),
        (r#"sh -c 'printf %s "$1" | head -n 3' sh {prompt}"#, "RP-1"),
    ] {
        let run = e.t.prepare_run(&Actor::User, req(&t, cmd)).unwrap();
        let mut out = String::new();
        let done = execute_run(&e.db, run.id, &mut |l| out.push_str(&format!("{l}\n"))).unwrap();
        assert_eq!(done.status, RunStatus::Succeeded, "{cmd}: {out}");
        assert!(out.contains(needle), "{cmd}: {out}");
    }
}

#[test]
fn cancelling_stops_the_whole_process_tree() {
    let e = setup();
    let t = task(&e, "Long job");
    let run =
        e.t.start_run(&Actor::User, req(&t, r#"sh -c "sleep 60 & sleep 60""#))
            .unwrap();
    wait_for(|| e.t.get_run(run.id).unwrap().pid.is_some());
    let pid = e.t.get_run(run.id).unwrap().pid.unwrap() as u32;
    assert!(runner::pid_alive(pid));

    let cancelled = e.t.cancel_run(&Actor::User, run.id, false).unwrap();
    assert_eq!(cancelled.status, RunStatus::Cancelled);
    wait_for(|| e.t.get_run(run.id).unwrap().ended_at.is_some());
    assert_eq!(
        e.t.get_run(run.id).unwrap().status,
        RunStatus::Cancelled,
        "cancel wins over the exit code"
    );
    wait_for(|| !runner::pid_alive(pid));
    // the claim is released right after the run row is finalized
    wait_for(|| {
        e.t.get_task(&Actor::User, &t.reference)
            .unwrap()
            .task
            .claimed_by
            .is_none()
    });
    assert!(matches!(
        e.t.cancel_run(&Actor::User, run.id, false),
        Err(Error::Conflict(_))
    ));
}

#[test]
fn lost_runs_are_marked_interrupted() {
    let e = setup();
    let t = task(&e, "Orphan");
    let run =
        e.t.prepare_run(&Actor::User, req(&t, "sh -c true"))
            .unwrap();
    e.t.conn()
        .execute("UPDATE runs SET pid = 999999 WHERE id = ?1", [run.id])
        .unwrap();
    assert_eq!(e.t.reconcile_runs().unwrap(), 1);
    let r = e.t.get_run(run.id).unwrap();
    assert_eq!(r.status, RunStatus::Interrupted);
    assert!(e
        .t
        .get_task(&Actor::User, &t.reference)
        .unwrap()
        .task
        .claimed_by
        .is_none());
}

#[test]
fn only_the_user_can_dispatch_and_blocked_tasks_wait() {
    let e = setup();
    let t = task(&e, "Guarded");
    let agent = Actor::agent("bot");
    assert!(matches!(
        e.t.prepare_run(&agent, req(&t, "sh -c true")),
        Err(Error::PermissionDenied { .. })
    ));
    assert!(matches!(
        e.t.list_runs(&agent, &RunFilter::default()),
        Err(Error::PermissionDenied { .. })
    ));
    assert!(matches!(
        api::dispatch(
            &e.t,
            &agent,
            "dispatch_task",
            serde_json::json!({ "task": t.reference, "agent": "bot" })
        ),
        Err(Error::PermissionDenied { .. })
    ));

    let blocker = task(&e, "First");
    e.t.add_dependency(&Actor::User, &t.reference, &blocker.reference)
        .unwrap();
    assert!(matches!(
        e.t.prepare_run(&Actor::User, req(&t, "sh -c true")),
        Err(Error::Conflict(_))
    ));

    // no repository → clear error
    let loose =
        e.t.create_task(
            &Actor::User,
            NewTask {
                title: "Loose".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let err =
        e.t.prepare_run(&Actor::User, req(&loose, "sh -c true"))
            .unwrap_err();
    assert!(err.to_string().contains("repository"), "{err}");
    // unknown agent without a configured command
    let plain = DispatchRequest {
        task: blocker.reference.clone(),
        agent: "mystery".into(),
        ..Default::default()
    };
    assert!(e
        .t
        .prepare_run(&Actor::User, plain)
        .unwrap_err()
        .to_string()
        .contains("no command configured"));
    // configured command is used
    e.t.set_setting(
        &Actor::User,
        "dispatch.agents",
        serde_json::json!({ "mystery": { "command": "sh -c true" } }),
    )
    .unwrap();
    let plain = DispatchRequest {
        task: blocker.reference.clone(),
        agent: "mystery".into(),
        worktree: Some(false),
        ..Default::default()
    };
    let run = e.t.prepare_run(&Actor::User, plain).unwrap();
    assert_eq!(run.command, "sh -c true");
    assert!(run.worktree.is_none());
    assert_eq!(
        Path::new(&run.cwd),
        e.repo.canonicalize().unwrap_or(e.repo.clone()).as_path()
    );
}
