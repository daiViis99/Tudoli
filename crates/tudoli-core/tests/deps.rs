use serde_json::json;
use tudoli_core::*;

fn setup() -> (Tudoli, Actor, Actor) {
    (
        Tudoli::open_in_memory().unwrap(),
        Actor::User,
        Actor::agent("claude"),
    )
}

fn task(t: &Tudoli, title: &str) -> Task {
    t.create_task(
        &Actor::User,
        NewTask {
            title: title.into(),
            assignee: Some("agent".into()),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn blocked_tasks_are_skipped_by_the_agent_queue() {
    let (t, user, agent) = setup();
    let a = task(&t, "A");
    let b = task(&t, "B");
    let b = t.add_dependency(&user, &b.reference, &a.reference).unwrap();
    assert!(b.blocked);
    assert_eq!(b.blocked_by, vec![a.reference.clone()]);

    let queue = t
        .agent_queue(&agent, &TaskFilter::default(), false)
        .unwrap();
    assert_eq!(
        queue.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["A"]
    );
    assert!(matches!(
        t.claim_task(&agent, &b.reference),
        Err(Error::Conflict(_))
    ));

    // blocked filter
    let only_blocked = t
        .list_tasks(
            &user,
            &TaskFilter {
                blocked: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(only_blocked.len(), 1);
    let ready = t
        .list_tasks(
            &user,
            &TaskFilter {
                blocked: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(ready.len(), 1);

    // finishing A unblocks B and says so in the log
    let mut policy = t.default_agent_policy().unwrap();
    policy.autonomy = Autonomy::Autonomous;
    t.set_agent_policy(&user, "claude", Some(policy)).unwrap();
    t.claim_task(&agent, &a.reference).unwrap();
    t.complete_task(&agent, &a.reference).unwrap();
    let b = t.get_task(&user, &b.reference).unwrap();
    assert!(!b.task.blocked && b.task.blocked_by.is_empty());
    assert_eq!(
        b.blockers.len(),
        1,
        "the finished blocker is still listed in detail"
    );
    assert!(b.history.iter().any(|e| e.action == "task.unblocked"));
    let next = t
        .claim_next(&agent, &TaskFilter::default(), false)
        .unwrap()
        .unwrap();
    assert_eq!(next.title, "B");
}

#[test]
fn cycles_and_self_dependencies_are_rejected() {
    let (t, user, _) = setup();
    let (a, b, c) = (task(&t, "A"), task(&t, "B"), task(&t, "C"));
    t.add_dependency(&user, &b.reference, &a.reference).unwrap();
    t.add_dependency(&user, &c.reference, &b.reference).unwrap();
    assert!(
        t.add_dependency(&user, &a.reference, &c.reference).is_err(),
        "A->C->B->A"
    );
    assert!(t.add_dependency(&user, &a.reference, &a.reference).is_err());
    // idempotent
    t.add_dependency(&user, &b.reference, &a.reference).unwrap();
    // removing works
    let c = t
        .remove_dependency(&user, &c.reference, &b.reference)
        .unwrap();
    assert!(!c.blocked);
    t.add_dependency(&user, &a.reference, &c.reference).unwrap();
}

#[test]
fn dependencies_via_create_and_update() {
    let (t, user, _) = setup();
    let a = task(&t, "A");
    let b = t
        .create_task(
            &user,
            NewTask {
                title: "B".into(),
                blocked_by: vec![a.reference.clone()],
                ..Default::default()
            },
        )
        .unwrap();
    assert!(b.blocked);
    let c = task(&t, "C");
    let c = t
        .update_task(
            &user,
            &c.reference,
            TaskPatch {
                add_blocked_by: vec![b.reference.clone()],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(c.blocked_by, vec![b.reference.clone()]);
    let c = t
        .update_task(
            &user,
            &c.reference,
            TaskPatch {
                remove_blocked_by: vec![b.reference.clone()],
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!c.blocked);
    // cancelling a blocker also resolves it
    t.update_task(
        &user,
        &a.reference,
        TaskPatch {
            status: Some("Cancelled".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!t.get_task(&user, &b.reference).unwrap().task.blocked);
    // deleting a blocker removes the dependency rows
    let d = task(&t, "D");
    let e = t
        .create_task(
            &user,
            NewTask {
                title: "E".into(),
                blocked_by: vec![d.reference.clone()],
                ..Default::default()
            },
        )
        .unwrap();
    t.delete_task(&user, &d.reference).unwrap();
    assert!(!t.get_task(&user, &e.reference).unwrap().task.blocked);
}

#[test]
fn create_plan_is_atomic() {
    let (t, user, agent) = setup();
    let plan: PlanInput = serde_json::from_value(json!({
        "goal": "Ship dark mode",
        "assignee": "agent:*",
        "tags": ["ui"],
        "steps": [
            { "title": "Design tokens" },
            { "title": "Implement toggle", "depends_on": [0] },
            { "title": "Write tests", "depends_on": [1], "priority": "high" },
            { "title": "Docs", "depends_on": [0, 2] }
        ]
    }))
    .unwrap();
    let res = t.create_plan(&agent, plan).unwrap();
    assert_eq!(res.goal.subtasks_total, 4);
    assert_eq!(res.steps[3].blocked_by.len(), 2);
    assert_eq!(res.steps[2].priority, Priority::High);
    assert_eq!(res.steps[0].created_by, "agent:claude");
    assert!(!res.steps[0].blocked && res.steps[1].blocked);

    // only the first step is available to agents
    let queue = t
        .agent_queue(
            &agent,
            &TaskFilter {
                parent: Some(res.goal.reference.clone()),
                ..Default::default()
            },
            false,
        )
        .unwrap();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].title, "Design tokens");

    // a cyclic plan creates nothing
    let before = t
        .list_tasks(
            &user,
            &TaskFilter {
                include_closed: true,
                ..Default::default()
            },
        )
        .unwrap()
        .len();
    let bad: PlanInput = serde_json::from_value(json!({
        "goal": "Broken",
        "steps": [
            { "title": "x", "depends_on": [1] },
            { "title": "y", "depends_on": [0] }
        ]
    }))
    .unwrap();
    assert!(t.create_plan(&user, bad).is_err());
    let after = t
        .list_tasks(
            &user,
            &TaskFilter {
                include_closed: true,
                ..Default::default()
            },
        )
        .unwrap()
        .len();
    assert_eq!(before, after, "rolled back completely");

    // validation
    let invalid: PlanInput = serde_json::from_value(
        json!({ "goal": "x", "steps": [{ "title": "a", "depends_on": [5] }] }),
    )
    .unwrap();
    assert!(t.create_plan(&user, invalid).is_err());
    assert!(t
        .create_plan(
            &user,
            PlanInput {
                goal: "x".into(),
                ..Default::default()
            }
        )
        .is_err());
}

#[test]
fn dispatch_exposes_plan_and_dependency_methods() {
    let (t, user, _) = setup();
    let plan = api::dispatch(
        &t,
        &user,
        "create_plan",
        json!({ "goal": "G", "steps": [{ "title": "one" }, { "title": "two", "depends_on": [0] }] }),
    )
    .unwrap();
    let two = plan["steps"][1]["ref"].as_str().unwrap().to_string();
    let one = plan["steps"][0]["ref"].as_str().unwrap().to_string();
    assert_eq!(plan["steps"][1]["blocked"], true);
    let r = api::dispatch(
        &t,
        &user,
        "remove_dependency",
        json!({ "ref": two, "blocked_by": one }),
    )
    .unwrap();
    assert_eq!(r["blocked"], false);
    let r = api::dispatch(
        &t,
        &user,
        "add_dependency",
        json!({ "ref": two, "blocked_by": one }),
    )
    .unwrap();
    assert_eq!(r["blocked"], true);
}

#[test]
fn a_task_deps_table_with_the_wrong_columns_is_repaired_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("t.db");
    drop(Tudoli::open(&db).unwrap());
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(
            "DROP TABLE task_deps; CREATE TABLE task_deps (task_id INTEGER, blocker_id INTEGER);",
        )
        .unwrap();
    }
    let t = Tudoli::open(&db).unwrap();
    assert!(t.list_tasks(&Actor::User, &TaskFilter::default()).is_ok());
}
