use serde_json::json;
use tudoli_core::*;

/// New agents start in `review` mode; most tests want them to finish tasks directly.
fn make_autonomous(t: &Tudoli, name: &str) {
    let mut policy = t.default_agent_policy().unwrap();
    policy.autonomy = Autonomy::Autonomous;
    t.set_agent_policy(&Actor::User, name, Some(policy))
        .unwrap();
}

fn setup() -> (Tudoli, Actor, Actor) {
    (
        Tudoli::open_in_memory().unwrap(),
        Actor::User,
        Actor::agent("claude"),
    )
}

fn project(t: &Tudoli, name: &str, key: &str) -> Project {
    t.create_project(
        &Actor::User,
        NewProject {
            name: name.into(),
            key: Some(key.into()),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn seeded_inbox_and_statuses() {
    let (t, user, _) = setup();
    let projects = t.list_projects(&user, false).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].key, "INBOX");
    let statuses = t.list_statuses(None).unwrap();
    assert_eq!(statuses.len(), 6);
}

#[test]
fn create_and_reference_tasks() {
    let (t, user, _) = setup();
    project(&t, "Web", "WEB");
    let a = t
        .create_task(
            &user,
            NewTask {
                title: "First".into(),
                project: Some("web".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let b = t
        .create_task(
            &user,
            NewTask {
                title: "Second".into(),
                project: Some("WEB".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(a.reference, "WEB-1");
    assert_eq!(b.reference, "WEB-2");
    assert_eq!(a.status, "Todo");
    assert_eq!(t.resolve_task("web-2").unwrap(), b.id);
    assert_eq!(t.resolve_task(&format!("#{}", a.id)).unwrap(), a.id);
    assert!(matches!(t.resolve_task("WEB-99"), Err(Error::NotFound(_))));

    let inbox = t
        .create_task(
            &user,
            NewTask {
                title: "Loose".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(inbox.reference, "INBOX-1");
}

#[test]
fn quick_add_fills_fields() {
    let (t, user, _) = setup();
    project(&t, "Api", "API");
    let task = t
        .quick_add(
            &user,
            "Fix auth #backend #bug !urgent @tomorrow ^api >claude",
            NewTask::default(),
        )
        .unwrap();
    assert_eq!(task.title, "Fix auth");
    assert_eq!(task.project_key, "API");
    assert_eq!(task.priority, Priority::Urgent);
    assert_eq!(task.tags, vec!["backend", "bug"]);
    assert_eq!(task.assignee.as_deref(), Some("agent:claude"));
    assert!(task.due_at.is_some() && task.due_all_day);
}

#[test]
fn update_records_diff_and_clears_fields() {
    let (t, user, agent) = setup();
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "Write docs".into(),
                due: Some("tomorrow".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let patch: TaskPatch = serde_json::from_value(json!({
        "title": "Write API docs", "priority": "high", "due": null, "add_tags": ["docs"], "status": "In Progress"
    }))
    .unwrap();
    let after = t.update_task(&agent, &task.reference, patch).unwrap();
    assert_eq!(after.title, "Write API docs");
    assert_eq!(after.priority, Priority::High);
    assert!(after.due_at.is_none());
    assert_eq!(after.tags, vec!["docs"]);
    assert_eq!(after.category, StatusCategory::InProgress);
    assert_eq!(after.updated_by, "agent:claude");

    let detail = t.get_task(&user, &task.reference).unwrap();
    let ev = &detail.history[0];
    assert_eq!(ev.action, "task.updated");
    assert_eq!(ev.actor, "agent:claude");
    assert!(ev.data.get("title").is_some());
    assert!(ev.data.get("status").is_some());
}

#[test]
fn completing_recurring_task_spawns_next() {
    let (t, user, _) = setup();
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "Weekly review".into(),
                due: Some("tomorrow 10:00".into()),
                recurrence: Some("weekly".into()),
                tags: vec!["ritual".into()],
                reminders: vec!["tomorrow 9:00".into()],
                ..Default::default()
            },
        )
        .unwrap();
    let res = t.complete_task(&user, &task.reference).unwrap();
    assert_eq!(res.task.category, StatusCategory::Done);
    assert!(res.task.completed_at.is_some());
    assert!(res.task.recurrence.is_none());
    let next = res.next.expect("next occurrence");
    assert_eq!(next.title, "Weekly review");
    assert_eq!(next.recurrence.as_deref(), Some("FREQ=WEEKLY"));
    assert_eq!(next.tags, vec!["ritual"]);
    assert_eq!(
        (next.due_at.unwrap() - task.due_at.unwrap()).num_days(),
        7,
        "due moves by one week"
    );
    let detail = t.get_task(&user, &next.reference).unwrap();
    assert_eq!(detail.reminders.len(), 1);

    // completing twice is idempotent
    assert!(t
        .complete_task(&user, &task.reference)
        .unwrap()
        .next
        .is_none());
    // reopening clears completed_at
    let reopened = t.reopen_task(&user, &task.reference).unwrap();
    assert!(reopened.completed_at.is_none());
}

#[test]
fn agent_permissions_are_enforced() {
    let (t, user, agent) = setup();
    let task = t
        .create_task(
            &agent,
            NewTask {
                title: "By agent".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(task.created_by, "agent:claude");

    // default policy: no delete
    let err = t.delete_task(&agent, &task.reference).unwrap_err();
    assert!(matches!(err, Error::PermissionDenied { .. }));
    assert_eq!(err.exit_code(), 3);

    // agents cannot change their own permissions or settings
    assert!(t
        .set_agent_policy(&agent, "claude", Some(AgentPolicy::default()))
        .is_err());
    assert!(t.set_setting(&agent, "theme", json!("dark")).is_err());

    // read-only agent
    let mut ro = AgentPolicy {
        permissions: AgentPermissions::none(),
        projects: None,
        autonomy: Autonomy::Autonomous,
    };
    ro.permissions.read = true;
    t.set_agent_policy(&user, "reader", Some(ro)).unwrap();
    let reader = Actor::agent("reader");
    assert!(t.list_tasks(&reader, &TaskFilter::default()).is_ok());
    assert!(t
        .create_task(
            &reader,
            NewTask {
                title: "x".into(),
                ..Default::default()
            }
        )
        .is_err());

    // project scope
    project(&t, "Secret", "SEC");
    let sec = t
        .create_task(
            &user,
            NewTask {
                title: "hidden".into(),
                project: Some("SEC".into()),
                ..Default::default()
            },
        )
        .unwrap();
    t.set_agent_policy(
        &user,
        "scoped",
        Some(AgentPolicy {
            permissions: AgentPermissions::all(),
            projects: Some(vec!["INBOX".into()]),
            autonomy: Autonomy::Autonomous,
        }),
    )
    .unwrap();
    let scoped = Actor::agent("scoped");
    let visible = t.list_tasks(&scoped, &TaskFilter::default()).unwrap();
    assert!(visible.iter().all(|t| t.project_key == "INBOX"));
    assert!(t.get_task(&scoped, &sec.reference).is_err());
    assert!(t
        .update_task(
            &scoped,
            &sec.reference,
            TaskPatch {
                title: Some("pwn".into()),
                ..Default::default()
            }
        )
        .is_err());

    // grant delete to claude
    let mut full = AgentPolicy::default();
    full.permissions.delete = true;
    t.set_agent_policy(&user, "claude", Some(full)).unwrap();
    assert!(t.delete_task(&agent, &task.reference).is_ok());

    let agents = t.list_agents().unwrap();
    assert!(agents.iter().any(|a| a.name == "claude" && a.custom));
}

#[test]
fn agent_queue_and_claims() {
    let (t, user, agent) = setup();
    let other = Actor::agent("codex");
    let low = t
        .create_task(
            &user,
            NewTask {
                title: "low".into(),
                assignee: Some("agent".into()),
                priority: Some(Priority::Low),
                ..Default::default()
            },
        )
        .unwrap();
    let high = t
        .create_task(
            &user,
            NewTask {
                title: "high".into(),
                assignee: Some("agent:*".into()),
                priority: Some(Priority::High),
                ..Default::default()
            },
        )
        .unwrap();
    let mine = t
        .create_task(
            &user,
            NewTask {
                title: "mine".into(),
                assignee: Some("claude".into()),
                ..Default::default()
            },
        )
        .unwrap();
    t.create_task(
        &user,
        NewTask {
            title: "for codex".into(),
            assignee: Some("codex".into()),
            ..Default::default()
        },
    )
    .unwrap();
    t.create_task(
        &user,
        NewTask {
            title: "unassigned".into(),
            ..Default::default()
        },
    )
    .unwrap();

    let queue = t
        .agent_queue(&agent, &TaskFilter::default(), false)
        .unwrap();
    let refs: Vec<_> = queue.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(refs, vec!["mine", "high", "low"]);

    let claimed = t
        .claim_next(&agent, &TaskFilter::default(), false)
        .unwrap()
        .unwrap();
    assert_eq!(claimed.id, mine.id);
    assert_eq!(claimed.claimed_by.as_deref(), Some("agent:claude"));
    assert_eq!(claimed.category, StatusCategory::InProgress);

    // another agent cannot claim it
    assert!(matches!(
        t.claim_task(&other, &mine.reference),
        Err(Error::Conflict(_))
    ));
    let next = t
        .claim_next(&other, &TaskFilter::default(), false)
        .unwrap()
        .unwrap();
    assert_eq!(next.title, "for codex");
    let next = t
        .claim_next(&other, &TaskFilter::default(), false)
        .unwrap()
        .unwrap();
    assert_eq!(next.id, high.id);

    let released = t.release_task(&agent, &mine.reference, false).unwrap();
    assert!(released.claimed_by.is_none());
    assert_eq!(released.category, StatusCategory::Todo);

    // user can't use claim_next
    assert!(t.claim_next(&user, &TaskFilter::default(), false).is_err());
    let _ = low;
    let agents = t.list_agents().unwrap();
    assert_eq!(
        agents
            .iter()
            .find(|a| a.name == "codex")
            .unwrap()
            .active_claims,
        2
    );
}

#[test]
fn filters_and_sorting() {
    let (t, user, _) = setup();
    for (title, prio, due, tags) in [
        ("a", Priority::Low, Some("today"), vec!["x"]),
        ("b", Priority::Urgent, Some("+3d"), vec!["x", "y"]),
        ("c", Priority::Medium, None, vec![]),
    ] {
        t.create_task(
            &user,
            NewTask {
                title: title.into(),
                priority: Some(prio),
                due: due.map(Into::into),
                tags: tags.into_iter().map(Into::into).collect(),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let by_prio = t
        .list_tasks(
            &user,
            &TaskFilter {
                sort: SortKey::Priority,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        by_prio.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["b", "c", "a"]
    );
    let tagged = t
        .list_tasks(
            &user,
            &TaskFilter {
                tags: vec!["x".into(), "#y".into()],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(tagged.len(), 1);
    let today = t
        .list_tasks(
            &user,
            &TaskFilter {
                due_before: Some("today".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(today.len(), 1);
    let search = t
        .list_tasks(
            &user,
            &TaskFilter {
                search: Some("INBOX-3".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(search[0].title, "c");

    t.complete_task(&user, "INBOX-1").unwrap();
    assert_eq!(
        t.list_tasks(&user, &TaskFilter::default()).unwrap().len(),
        2
    );
    let all = t
        .list_tasks(
            &user,
            &TaskFilter {
                include_closed: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(all.len(), 3);
    let done = t
        .list_tasks(
            &user,
            &TaskFilter {
                category: vec![StatusCategory::Done],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(done.len(), 1);
}

#[test]
fn subtasks_and_moving_projects() {
    let (t, user, _) = setup();
    project(&t, "Core", "CORE");
    let parent = t
        .create_task(
            &user,
            NewTask {
                title: "Epic".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let child = t
        .create_task(
            &user,
            NewTask {
                title: "Step".into(),
                parent: Some(parent.reference.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(child.parent_id, Some(parent.id));
    let p = t.get_task(&user, &parent.reference).unwrap();
    assert_eq!(p.subtasks.len(), 1);
    assert_eq!(p.task.subtasks_total, 1);

    // cycles are rejected
    let cyc = t.update_task(
        &user,
        &parent.reference,
        TaskPatch {
            parent: Some(Some(child.reference.clone())),
            ..Default::default()
        },
    );
    assert!(cyc.is_err());

    let moved = t
        .update_task(
            &user,
            &parent.reference,
            TaskPatch {
                project: Some("CORE".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(moved.project_key, "CORE");
    let child = t.get_task(&user, &child.id.to_string()).unwrap().task;
    assert_eq!(child.project_key, "CORE");
}

#[test]
fn custom_fields_validate() {
    let (t, user, _) = setup();
    t.create_field_def(
        &user,
        NewFieldDef {
            name: "Points".into(),
            kind: FieldKind::Number,
            project_id: None,
            options: vec![],
        },
    )
    .unwrap();
    t.create_field_def(
        &user,
        NewFieldDef {
            name: "Env".into(),
            kind: FieldKind::Select,
            project_id: None,
            options: vec!["dev".into(), "prod".into()],
        },
    )
    .unwrap();
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "deploy".into(),
                fields: [
                    ("points".to_string(), json!("5")),
                    ("env".to_string(), json!("PROD")),
                ]
                .into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(task.fields["Points"], json!(5.0));
    assert_eq!(task.fields["Env"], json!("prod"));
    let bad = t.update_task(
        &user,
        &task.reference,
        TaskPatch {
            fields: [("env".to_string(), json!("staging"))].into(),
            ..Default::default()
        },
    );
    assert!(bad.is_err());
    let cleared = t
        .update_task(
            &user,
            &task.reference,
            TaskPatch {
                fields: [("env".to_string(), serde_json::Value::Null)].into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!cleared.fields.contains_key("Env"));
}

#[test]
fn project_resolution_by_path() {
    let (t, user, _) = setup();
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("src/deep");
    std::fs::create_dir_all(&sub).unwrap();
    t.create_project(
        &user,
        NewProject {
            name: "Repo".into(),
            repo_path: Some(dir.path().display().to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    let found = t.project_for_path(&sub).unwrap().unwrap();
    assert_eq!(found.key, "REPO");
    assert!(t
        .project_for_path(std::path::Path::new("/"))
        .unwrap()
        .is_none());
    // the same repo cannot be linked twice
    let dup = t.create_project(
        &user,
        NewProject {
            name: "Dup".into(),
            repo_path: Some(dir.path().display().to_string()),
            ..Default::default()
        },
    );
    assert!(matches!(dup, Err(Error::Conflict(_))));
}

#[test]
fn scheduling_and_agenda() {
    let (t, user, agent) = setup();
    let task = t
        .create_task(
            &user,
            NewTask {
                title: "Pairing".into(),
                ..Default::default()
            },
        )
        .unwrap();
    let res = api::dispatch(
        &t,
        &agent,
        "schedule_task",
        json!({ "ref": task.reference, "start": "tomorrow 14:00", "duration_min": 90, "remind": "tomorrow 13:45" }),
    )
    .unwrap();
    let t2: Task = serde_json::from_value(res["task"].clone()).unwrap();
    assert_eq!(
        (t2.scheduled_end.unwrap() - t2.scheduled_start.unwrap()).num_minutes(),
        90
    );
    assert!(res["reminder"]["id"].is_number());

    // moving the block keeps its duration
    let moved = t
        .update_task(
            &user,
            &task.reference,
            TaskPatch {
                scheduled_start: Some(Some("tomorrow 16:00".into())),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        (moved.scheduled_end.unwrap() - moved.scheduled_start.unwrap()).num_minutes(),
        90
    );

    t.create_task(
        &user,
        NewTask {
            title: "Overdue".into(),
            due: Some("yesterday".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let agenda = t.agenda(&user, None, 7, None).unwrap();
    assert!(agenda[0].overdue);
    assert_eq!(agenda[0].tasks[0].title, "Overdue");
    assert!(agenda
        .iter()
        .any(|d| d.tasks.iter().any(|t| t.title == "Pairing")));

    let due = t
        .due_reminders(chrono::Utc::now() + chrono::Duration::days(2))
        .unwrap();
    assert_eq!(due.len(), 1);
    t.mark_reminder_fired(due[0].reminder.id).unwrap();
    assert!(t
        .due_reminders(chrono::Utc::now() + chrono::Duration::days(2))
        .unwrap()
        .is_empty());
}

#[test]
fn dispatch_round_trip_and_events() {
    let (t, user, agent) = setup();
    make_autonomous(&t, "claude");
    let before = t.last_seq().unwrap();
    let created = api::dispatch(
        &t,
        &agent,
        "quick_add",
        json!({ "text": "Ship it !high #release" }),
    )
    .unwrap();
    assert_eq!(created["priority"], "high");
    let r = created["ref"].as_str().unwrap().to_string();
    api::dispatch(
        &t,
        &agent,
        "add_comment",
        json!({ "ref": r, "body": "Started working" }),
    )
    .unwrap();
    let done = api::dispatch(&t, &agent, "complete_task", json!({ "ref": r })).unwrap();
    assert_eq!(done["task"]["category"], "done");
    assert!(t.last_seq().unwrap() >= before + 3);

    let events = t
        .list_events(
            &user,
            &EventFilter {
                actor: Some("agents".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].action, "task.completed");

    let ctx = api::dispatch(&t, &agent, "get_context", json!({})).unwrap();
    assert_eq!(ctx["counts"]["done"], 1);
    assert!(api::dispatch(&t, &agent, "nope", json!({})).is_err());
    let preview = api::dispatch(&t, &user, "parse_quick_add", json!({ "text": "x #y" })).unwrap();
    assert_eq!(preview["tags"][0], "y");
    let export = api::dispatch(&t, &user, "export", json!({})).unwrap();
    assert_eq!(export["tasks"].as_array().unwrap().len(), 1);
}

#[test]
fn saved_views_and_settings() {
    let (t, user, _) = setup();
    let view = t
        .save_view(
            &user,
            ViewInput {
                name: "Urgent bugs".into(),
                layout: ViewLayout::Kanban,
                filter: TaskFilter {
                    tags: vec!["bug".into()],
                    min_priority: Some(Priority::High),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(view.filter.tags, vec!["bug"]);
    let updated = t
        .save_view(
            &user,
            ViewInput {
                id: Some(view.id),
                name: "Hot bugs".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated.name, "Hot bugs");
    t.set_setting(&user, "ui.theme", json!({ "id": "nord" }))
        .unwrap();
    assert_eq!(t.get_setting("ui.theme").unwrap().unwrap()["id"], "nord");
    t.set_setting(&user, "ui.theme", serde_json::Value::Null)
        .unwrap();
    assert!(t.get_setting("ui.theme").unwrap().is_none());
}

#[test]
fn file_database_is_shared_between_connections() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    let a = Tudoli::open(&path).unwrap();
    let b = Tudoli::open(&path).unwrap();
    a.create_task(
        &Actor::User,
        NewTask {
            title: "shared".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let seen = b.list_tasks(&Actor::User, &TaskFilter::default()).unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(a.last_seq().unwrap(), b.last_seq().unwrap());
}

#[test]
fn project_templates_add_statuses_fields_and_starter_tasks() {
    let t = Tudoli::open_in_memory().unwrap();
    let p = t
        .create_project(
            &Actor::User,
            NewProject {
                name: "Home".into(),
                template: Some("home".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(p.kind, "home");
    assert!(p.repo_path.is_none());
    assert_eq!(p.icon.as_deref(), Some("home"));
    let statuses = t.list_statuses(Some(p.id)).unwrap();
    assert!(statuses.iter().any(|s| s.name == "Waiting"));
    let fields = t.list_field_defs(Some(p.id)).unwrap();
    assert!(fields.iter().any(|f| f.name == "Room"));
    let tasks = t
        .list_tasks(
            &Actor::User,
            &TaskFilter {
                project: Some(p.key.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(tasks.len() >= 3);
    assert!(tasks
        .iter()
        .any(|x| x.title == "Take out the bins" && x.recurrence.is_some() && x.due_at.is_some()));
    // other projects are untouched, and a plain project stays a code project
    let plain = t
        .create_project(
            &Actor::User,
            NewProject {
                name: "Plain".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(plain.kind, "code");
    assert!(t
        .list_statuses(Some(plain.id))
        .unwrap()
        .iter()
        .all(|s| s.name != "Waiting"));
    // unknown templates are rejected without creating anything
    let err = t
        .create_project(
            &Actor::User,
            NewProject {
                name: "X".into(),
                template: Some("nope".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert_eq!(err.code(), "not_found");
    assert!(templates::list().len() >= 7);
}
