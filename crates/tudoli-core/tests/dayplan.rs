use chrono::{Local, TimeZone};
use serde_json::json;
use tudoli_core::*;

fn add(t: &Tudoli, title: &str, extra: serde_json::Value) -> Task {
    let mut v = json!({ "title": title });
    v.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    t.create_task(&Actor::User, serde_json::from_value(v).unwrap())
        .unwrap()
}

fn plan(t: &Tudoli, date: &str) -> DayPlan {
    // "now" is far in the past so the whole working day is available
    let now = Local.with_ymd_and_hms(2030, 6, 1, 8, 0, 0).unwrap();
    t.plan_day_at(
        &Actor::User,
        PlanDayRequest {
            date: Some(date.into()),
            ..Default::default()
        },
        now,
    )
    .unwrap()
}

#[test]
fn plans_a_day_around_existing_commitments() {
    let t = Tudoli::open_in_memory().unwrap();
    let day = "2030-06-12";
    add(
        &t,
        "Overdue report",
        json!({ "due": "2030-06-10", "estimate_min": 60 }),
    );
    add(
        &t,
        "Urgent call",
        json!({ "due": day, "priority": "urgent", "estimate_min": 30 }),
    );
    add(&t, "Write blog", json!({ "due": day, "estimate_min": 90 }));
    add(&t, "Tidy desk", json!({ "due": day }));
    add(
        &t,
        "Meeting",
        json!({ "scheduled_start": "2030-06-12T10:00:00", "scheduled_end": "2030-06-12T11:30:00" }),
    );
    add(&t, "Next week", json!({ "due": "2030-06-20" }));
    add(
        &t,
        "For the agent",
        json!({ "due": day, "assignee": "agent:claude" }),
    );
    let blocker = add(&t, "Blocker", json!({ "due": "2030-06-30" }));
    let waiting = add(&t, "Waiting task", json!({ "due": day }));
    t.add_dependency(&Actor::User, &waiting.reference, &blocker.reference)
        .unwrap();

    let p = plan(&t, day);
    let titles: Vec<&str> = p.blocks.iter().map(|b| b.title.as_str()).collect();
    // urgent due-today ranks with the overdue work; the rest follows by priority/size
    assert_eq!(titles[0], "Urgent call", "{titles:?}");
    assert!(
        titles.contains(&"Overdue report")
            && titles.contains(&"Write blog")
            && titles.contains(&"Tidy desk")
    );
    assert!(
        !titles.contains(&"Next week")
            && !titles.contains(&"For the agent")
            && !titles.contains(&"Meeting")
    );
    assert_eq!(p.overdue, 1);
    assert_eq!(p.fixed.len(), 1);
    assert_eq!(p.fixed_min, 90);
    // nothing overlaps the meeting or another block, and everything is inside working hours
    let mut all: Vec<_> = p.blocks.iter().map(|b| (b.start, b.end)).collect();
    all.extend(p.fixed.iter().map(|b| (b.start, b.end)));
    all.sort();
    for w in all.windows(2) {
        assert!(w[0].1 <= w[1].0, "overlap: {all:?}");
    }
    assert!(all
        .iter()
        .all(|(s, e)| *s >= p.day_start && *e <= p.day_end));
    assert!(p
        .leftovers
        .iter()
        .any(|l| l.title == "Waiting task" && l.reason.contains("waiting")));
    assert_eq!(p.planned_min, 60 + 30 + 90 + 30);
}

#[test]
fn what_does_not_fit_becomes_a_leftover_and_apply_schedules_atomically() {
    let t = Tudoli::open_in_memory().unwrap();
    let day = "2030-06-12";
    let big = add(&t, "Huge", json!({ "due": day, "estimate_min": 600 }));
    let small = add(&t, "Small", json!({ "due": day, "estimate_min": 20 }));
    let p = plan(&t, day);
    assert_eq!(p.blocks.len(), 1);
    assert!(p
        .leftovers
        .iter()
        .any(|l| l.title == "Huge" && l.reason == "no free time left"));

    let b = &p.blocks[0];
    let res = t
        .apply_day_plan(
            &Actor::User,
            ApplyDayPlan {
                blocks: vec![ApplyBlock {
                    reference: b.reference.clone(),
                    start: b.start.to_rfc3339(),
                    end: b.end.to_rfc3339(),
                }],
                defer: vec![big.reference.clone()],
                defer_to: Some("2030-06-13".into()),
            },
        )
        .unwrap();
    assert_eq!(res.scheduled, vec![small.reference.clone()]);
    assert_eq!(res.deferred, vec![big.reference.clone()]);
    let s = t.get_task(&Actor::User, &small.reference).unwrap().task;
    assert_eq!(s.scheduled_start, Some(b.start));
    // re-planning now treats it as a fixed commitment
    let again = plan(&t, day);
    assert_eq!(again.fixed.len(), 1);
    assert!(again.blocks.is_empty());

    // a bad block rolls the whole thing back
    let err = t.apply_day_plan(
        &Actor::User,
        ApplyDayPlan {
            blocks: vec![
                ApplyBlock {
                    reference: big.reference.clone(),
                    start: "2030-06-13T09:00:00".into(),
                    end: "2030-06-13T10:00:00".into(),
                },
                ApplyBlock {
                    reference: "NOPE-9".into(),
                    start: "2030-06-13T10:00:00".into(),
                    end: "2030-06-13T11:00:00".into(),
                },
            ],
            ..Default::default()
        },
    );
    assert!(err.is_err());
    let after = t.get_task(&Actor::User, &big.reference).unwrap().task;
    assert!(after.scheduled_start.is_none(), "rolled back");
}

#[test]
fn today_only_uses_what_is_left_of_the_day() {
    let t = Tudoli::open_in_memory().unwrap();
    let now = Local.with_ymd_and_hms(2030, 6, 12, 17, 40, 0).unwrap();
    add(
        &t,
        "Late task",
        json!({ "due": "2030-06-12", "estimate_min": 60 }),
    );
    let p = t
        .plan_day_at(&Actor::User, PlanDayRequest::default(), now)
        .unwrap();
    // only 20 minutes remain before 18:00, so the hour-long task cannot be placed
    assert!(p.blocks.is_empty());
    assert!(p.free_min <= 20);
    assert_eq!(p.leftovers.len(), 1);
    // validation
    assert!(t
        .plan_day_at(
            &Actor::User,
            PlanDayRequest {
                start: Some("18:00".into()),
                end: Some("09:00".into()),
                ..Default::default()
            },
            now
        )
        .is_err());
}
