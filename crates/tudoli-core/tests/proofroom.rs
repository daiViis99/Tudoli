use serde_json::{json, Value};
use tudoli_core::*;

fn setup() -> (Tudoli, Task) {
    let t = Tudoli::open_in_memory().unwrap();
    let mut policy = t.default_agent_policy().unwrap();
    policy.autonomy = Autonomy::Review;
    t.set_agent_policy(&Actor::User, "claude", Some(policy))
        .unwrap();
    let task = t
        .create_task(
            &Actor::User,
            NewTask {
                title: "Sword icon".into(),
                assignee: Some("agent:claude".into()),
                ..Default::default()
            },
        )
        .unwrap();
    (t, task)
}

fn feed(cursor: &str, tasks: Value, reports: Value) -> Value {
    json!({ "cursor": cursor, "more": false, "tasks": tasks, "reports": reports })
}

fn pr_task(reference: &str, status: &str, version: i64, verdict: &str, feedback: Value) -> Value {
    json!({
        "id": 7, "external_ref": reference, "project": { "slug": "game", "name": "Game" },
        "title": "Ikona meče", "status": status, "integrated": false, "version": version,
        "verdict": verdict, "url": "https://proofroom.example/t/7", "feedback": feedback
    })
}

fn sync(t: &Tudoli, v: Value) -> ProofroomSyncResult {
    serde_json::from_value(api::dispatch(t, &Actor::User, "apply_proofroom_sync", v).unwrap())
        .unwrap()
}

#[test]
fn review_return_and_approval_are_mirrored_once() {
    let (t, task) = setup();
    let agent = Actor::agent("claude");
    let r = &task.reference;
    t.claim_task(&agent, r).unwrap();

    // Agent submitted v1 in Proofroom → Review, link + URL stored.
    let res = sync(
        &t,
        feed(
            "c1",
            json!([pr_task(r, "in_review", 1, "pending", json!([]))]),
            json!([]),
        ),
    );
    assert_eq!(res.linked, vec![r.clone()]);
    assert_eq!(res.changes.len(), 1);
    let now = t.get_task(&Actor::User, r).unwrap().task;
    assert_eq!(now.status, "Review");
    assert!(now
        .links
        .iter()
        .any(|l| l == "https://proofroom.example/t/7"));
    assert_eq!(
        t.get_setting("proofroom.cursor").unwrap(),
        Some(json!("c1"))
    );

    // The same state again changes nothing.
    let res = sync(
        &t,
        feed(
            "c2",
            json!([pr_task(r, "in_review", 1, "pending", json!([]))]),
            json!([]),
        ),
    );
    assert!(res.changes.is_empty() && res.linked.is_empty());

    // Agent also asked for review in Tudoli; the return in Proofroom rejects it.
    t.complete_task(&agent, r).unwrap();
    let res = sync(
        &t,
        feed(
            "c3",
            json!([pr_task(
                r,
                "returned",
                1,
                "returned",
                json!([{ "id": 1, "body": "Čepel je moc krátká." }])
            )]),
            json!([]),
        ),
    );
    assert_eq!(res.changes.len(), 1);
    let detail = t.get_task(&Actor::User, r).unwrap();
    assert_eq!(detail.task.category, StatusCategory::Todo);
    assert!(detail.task.claimed_by.is_none());
    assert_eq!(detail.task.assignee.as_deref(), Some("agent:claude"));
    assert!(detail
        .comments
        .iter()
        .any(|c| c.body.contains("Čepel je moc krátká.") && c.body.contains("returned v1")));
    let queue = t
        .agent_queue(&agent, &TaskFilter::default(), false)
        .unwrap();
    assert!(
        queue.iter().any(|q| &q.reference == r),
        "back in the agent queue"
    );
    let pending = t
        .list_proposals(
            &Actor::User,
            &ProposalFilter {
                status: Some(ProposalStatus::Pending),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(pending.is_empty());

    // Agent picks up the feedback (in_progress, verdict still returned): no second return.
    let res = sync(
        &t,
        feed(
            "c4",
            json!([pr_task(r, "in_progress", 1, "returned", json!([]))]),
            json!([]),
        ),
    );
    assert!(res.changes.iter().all(|c| !c.contains("returned")));

    // v2 approved → Done.
    sync(
        &t,
        feed(
            "c5",
            json!([pr_task(r, "in_review", 2, "pending", json!([]))]),
            json!([]),
        ),
    );
    let res = sync(
        &t,
        feed(
            "c6",
            json!([pr_task(r, "in_game", 2, "approved", json!([]))]),
            json!([]),
        ),
    );
    assert_eq!(res.changes.len(), 1);
    let done = t.get_task(&Actor::User, r).unwrap().task;
    assert_eq!(done.category, StatusCategory::Done);

    let links = t
        .list_external_links(&ExternalLinkFilter {
            task: Some(r.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].state, "in_game|2|approved");
}

#[test]
fn unknown_refs_and_reports() {
    let (t, task) = setup();
    let report = |id: i64, waiting: i64| {
        json!({
            "id": id, "agent": "claude", "project": { "slug": "game", "name": "Game" },
            "summary": "Ikony hotové.", "url": "https://proofroom.example/p/game",
            "waiting_for_review": waiting,
            "tasks": [{ "id": 7, "title": "Ikona meče", "status": "in_review", "external_ref": task.reference }]
        })
    };
    // First sync: old reports with nothing to review are skipped.
    let res = sync(
        &t,
        feed(
            "c1",
            json!([pr_task("NOPE-1", "in_review", 1, "pending", json!([]))]),
            json!([report(1, 0), report(2, 1)]),
        ),
    );
    assert_eq!(res.unknown_refs, vec!["NOPE-1".to_string()]);
    assert_eq!(res.reports.len(), 1);
    let inbox = t
        .list_tasks(
            &Actor::User,
            &TaskFilter {
                project: Some("INBOX".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let created = inbox
        .iter()
        .find(|x| x.title.contains("claude finished work on Game"))
        .unwrap();
    assert!(created.title.contains("1 waiting"));
    assert!(created.description.contains(&task.reference));

    // Seen reports are not created again; new ones are, even without pending review.
    let res = sync(
        &t,
        feed("c2", json!([]), json!([report(2, 1), report(3, 0)])),
    );
    assert_eq!(res.reports.len(), 1);
}

#[test]
fn agents_cannot_apply_a_sync() {
    let (t, _) = setup();
    let err = api::dispatch(
        &t,
        &Actor::agent("claude"),
        "apply_proofroom_sync",
        feed("c", json!([]), json!([])),
    )
    .unwrap_err();
    assert!(matches!(err, Error::PermissionDenied { .. }));
}
