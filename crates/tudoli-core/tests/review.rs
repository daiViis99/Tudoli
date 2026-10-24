use serde_json::json;
use tudoli_core::*;

fn setup(level: Autonomy) -> (Tudoli, Actor, Actor) {
    let t = Tudoli::open_in_memory().unwrap();
    let mut policy = t.default_agent_policy().unwrap();
    policy.autonomy = level;
    t.set_agent_policy(&Actor::User, "claude", Some(policy))
        .unwrap();
    (t, Actor::User, Actor::agent("claude"))
}

#[test]
fn legacy_policies_stay_autonomous_new_default_is_review() {
    let legacy: AgentPolicy = serde_json::from_value(json!({
        "read": true, "create": true, "update": true, "delete": false,
        "schedule": true, "claim": true, "comment": true
    }))
    .unwrap();
    assert_eq!(legacy.autonomy, Autonomy::Autonomous);
    assert_eq!(AgentPolicy::default().autonomy, Autonomy::Review);
}

#[test]
fn review_mode_turns_completion_into_a_review_request() {
    let (t, user, agent) = setup(Autonomy::Review);
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "Fix bug".into(),
                ..Default::default()
            },
        )
        .unwrap();
    t.claim_task(&agent, &task.reference).unwrap();

    let res = t.complete_task(&agent, &task.reference).unwrap();
    assert!(res.review_requested);
    assert_eq!(res.task.status, "Review");
    assert_eq!(res.task.category, StatusCategory::InProgress);
    assert!(res.task.completed_at.is_none());

    // calling it again does not create a second request
    t.complete_task(&agent, &task.reference).unwrap();
    let pending = t
        .list_proposals(
            &user,
            &ProposalFilter {
                status: Some(ProposalStatus::Pending),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, ProposalKind::Review);
    assert_eq!(
        pending[0].task_ref.as_deref(),
        Some(task.reference.as_str())
    );

    // editing the status to Done is redirected too
    let other = t
        .create_task(
            &user,
            NewTask {
                title: "Other".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let patched = t
        .update_task(
            &agent,
            &other.reference,
            TaskPatch {
                status: Some("Done".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(patched.status, "Review");
    assert_eq!(
        t.list_proposals(
            &user,
            &ProposalFilter {
                status: Some(ProposalStatus::Pending),
                ..Default::default()
            }
        )
        .unwrap()
        .len(),
        2
    );

    // approving completes the task as the user (and unblocks / recurs normally)
    let approved = t.decide_proposal(&user, pending[0].id, true, None).unwrap();
    assert_eq!(approved.status, ProposalStatus::Approved);
    assert_eq!(approved.decided_by.as_deref(), Some("user"));
    let done = t.get_task(&user, &task.reference).unwrap();
    assert_eq!(done.task.category, StatusCategory::Done);

    // deciding twice is a conflict
    assert!(matches!(
        t.decide_proposal(&user, approved.id, true, None),
        Err(Error::Conflict(_))
    ));
}

#[test]
fn rejecting_a_review_sends_the_task_back_with_a_note() {
    let (t, user, agent) = setup(Autonomy::Review);
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "Refactor".into(),
                ..Default::default()
            },
        )
        .unwrap();
    t.claim_task(&agent, &task.reference).unwrap();
    t.complete_task(&agent, &task.reference).unwrap();
    let p = t
        .list_proposals(&user, &ProposalFilter::default())
        .unwrap()
        .remove(0);
    let rejected = t
        .decide_proposal(&user, p.id, false, Some("tests are missing".into()))
        .unwrap();
    assert_eq!(rejected.status, ProposalStatus::Rejected);

    let detail = t.get_task(&agent, &task.reference).unwrap();
    assert_eq!(detail.task.status, "In Progress");
    assert!(detail
        .comments
        .last()
        .unwrap()
        .body
        .contains("tests are missing"));
    // the agent can read its own decision
    let mine = t
        .list_proposals(&agent, &ProposalFilter::default())
        .unwrap();
    assert_eq!(mine[0].note.as_deref(), Some("tests are missing"));
}

#[test]
fn suggest_mode_stores_proposals_and_replays_them_on_approval() {
    let (t, user, agent) = setup(Autonomy::Suggest);
    let res = api::dispatch(
        &t,
        &agent,
        "create_task",
        json!({ "title": "Idea: cache layer", "priority": "high" }),
    )
    .unwrap();
    // success-shaped response, not an error
    assert_eq!(res["pending_review"], true);
    let pid = res["proposal_id"].as_i64().unwrap();
    assert!(
        t.list_tasks(&user, &TaskFilter::default())
            .unwrap()
            .is_empty(),
        "nothing applied yet"
    );

    // comments, claims and reads are not gated
    let existing = t
        .create_task(
            &user,
            NewTask {
                title: "Existing".into(),
                ..Default::default()
            },
        )
        .unwrap();
    api::dispatch(
        &t,
        &agent,
        "add_comment",
        json!({ "ref": existing.reference, "body": "hello" }),
    )
    .unwrap();
    api::dispatch(&t, &agent, "list_tasks", json!({})).unwrap();

    // other mutations are gated, including completion
    let res = api::dispatch(
        &t,
        &agent,
        "complete_task",
        json!({ "ref": existing.reference }),
    )
    .unwrap();
    assert_eq!(res["pending_review"], true);
    assert_eq!(
        t.get_task(&user, &existing.reference)
            .unwrap()
            .task
            .category,
        StatusCategory::Todo
    );

    let pending = t
        .list_proposals(
            &user,
            &ProposalFilter {
                status: Some(ProposalStatus::Pending),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(pending.len(), 2);
    assert!(pending
        .iter()
        .any(|p| p.summary.contains("Idea: cache layer")));

    // approval replays the call as the agent
    let approved = t.decide_proposal(&user, pid, true, None).unwrap();
    assert_eq!(approved.status, ProposalStatus::Approved);
    let tasks = t.list_tasks(&user, &TaskFilter::default()).unwrap();
    let created = tasks
        .iter()
        .find(|t| t.title == "Idea: cache layer")
        .unwrap();
    assert_eq!(created.created_by, "agent:claude");
    assert_eq!(created.priority, Priority::High);

    // rejection leaves everything untouched
    let other = pending.iter().find(|p| p.id != pid).unwrap();
    t.decide_proposal(&user, other.id, false, Some("not yet".into()))
        .unwrap();
    assert_eq!(
        t.get_task(&user, &existing.reference)
            .unwrap()
            .task
            .category,
        StatusCategory::Todo
    );
}

#[test]
fn agents_cannot_decide_or_see_other_agents_proposals() {
    let (t, user, agent) = setup(Autonomy::Suggest);
    let res = api::dispatch(&t, &agent, "create_task", json!({ "title": "x" })).unwrap();
    let pid = res["proposal_id"].as_i64().unwrap();

    // self-approval, even through the dispatcher
    let err = api::dispatch(&t, &agent, "decide_proposal", json!({ "id": pid })).unwrap_err();
    assert!(matches!(err, Error::PermissionDenied { .. }));
    assert_eq!(t.get_proposal(pid).unwrap().status, ProposalStatus::Pending);

    // another agent sees none of it
    let other = Actor::agent("codex");
    assert!(t
        .list_proposals(&other, &ProposalFilter::default())
        .unwrap()
        .is_empty());
    assert_eq!(
        t.list_proposals(&agent, &ProposalFilter::default())
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        t.list_proposals(
            &user,
            &ProposalFilter {
                actor: Some("agents".into()),
                ..Default::default()
            }
        )
        .unwrap()
        .len(),
        1
    );
}

#[test]
fn autonomous_agents_apply_changes_directly_and_failed_replays_roll_back() {
    let (t, user, agent) = setup(Autonomy::Autonomous);
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "Direct".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let res = t.complete_task(&agent, &task.reference).unwrap();
    assert!(!res.review_requested);
    assert_eq!(res.task.category, StatusCategory::Done);

    // a proposal that cannot be replayed fails loudly and stays pending
    let (t, user, agent) = setup(Autonomy::Suggest);
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "Target".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let res = api::dispatch(
        &t,
        &agent,
        "update_task",
        json!({ "ref": task.reference, "status": "No such status" }),
    )
    .unwrap();
    let pid = res["proposal_id"].as_i64().unwrap();
    assert!(t.decide_proposal(&user, pid, true, None).is_err());
    assert_eq!(t.get_proposal(pid).unwrap().status, ProposalStatus::Pending);
    // deleting the task discards proposals that were about it
    t.delete_task(&user, &task.reference).unwrap();
    assert!(t.get_proposal(pid).is_err());
}

#[test]
fn review_without_a_review_status_completes_directly() {
    let (t, user, agent) = setup(Autonomy::Review);
    let review = t
        .list_statuses(None)
        .unwrap()
        .into_iter()
        .find(|s| s.name == "Review")
        .unwrap();
    t.delete_status(&user, review.id, None).unwrap();
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "No review column".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let res = t.complete_task(&agent, &task.reference).unwrap();
    assert!(!res.review_requested);
    assert_eq!(res.task.category, StatusCategory::Done);
}
