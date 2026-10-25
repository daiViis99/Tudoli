use serde_json::json;
use tudoli_core::*;

fn call(t: &Tudoli, m: &str, p: serde_json::Value) -> serde_json::Value {
    api::dispatch(t, &Actor::User, m, p).unwrap()
}

#[test]
fn habits_can_be_created_checked_and_unchecked() {
    let t = Tudoli::open_in_memory().unwrap();
    let h = call(&t, "create_habit", json!({ "name": "Run", "target": 3 }));
    assert_eq!(h["cadence"], "weekly");
    assert_eq!(h["target"], 3);
    assert_eq!(h["due_today"], true);
    let id = h["id"].as_i64().unwrap();

    let h = call(&t, "check_habit", json!({ "id": id }));
    assert_eq!(h["done_today"], true);
    assert_eq!(h["week_count"], 1);
    assert_eq!(h["total"], 1);
    // checking again changes nothing
    let h = call(&t, "check_habit", json!({ "id": id }));
    assert_eq!(h["total"], 1);
    let h = call(&t, "check_habit", json!({ "id": id, "day": "yesterday" }));
    assert_eq!(h["total"], 2);
    assert_eq!(h["recent"].as_array().unwrap().len(), 14);
    assert_eq!(h["recent"][13]["done"], true);

    // not in the future
    let err = api::dispatch(
        &t,
        &Actor::User,
        "check_habit",
        json!({ "id": id, "day": "2999-01-01" }),
    )
    .unwrap_err();
    assert_eq!(err.code(), "invalid_input");

    let h = call(&t, "uncheck_habit", json!({ "id": id }));
    assert_eq!(h["done_today"], false);
    assert_eq!(h["total"], 1);

    // weekday habits and validation
    let h = call(
        &t,
        "create_habit",
        json!({ "name": "Gym", "days": ["Mon", "wednesday"] }),
    );
    assert_eq!(h["cadence"], "days");
    assert_eq!(h["days"], json!(["mon", "wed"]));
    assert!(api::dispatch(
        &t,
        &Actor::User,
        "create_habit",
        json!({ "name": "x", "days": ["funday"] })
    )
    .is_err());
    assert!(api::dispatch(
        &t,
        &Actor::User,
        "create_habit",
        json!({ "name": "x", "target": 9 })
    )
    .is_err());
    assert_eq!(
        call(&t, "list_habits", json!({})).as_array().unwrap().len(),
        2
    );

    // archiving hides it; deleting removes it with its check-ins
    call(&t, "update_habit", json!({ "id": id, "archived": true }));
    assert_eq!(
        call(&t, "list_habits", json!({})).as_array().unwrap().len(),
        1
    );
    assert_eq!(
        call(&t, "list_habits", json!({ "include_archived": true }))
            .as_array()
            .unwrap()
            .len(),
        2
    );
    call(&t, "delete_habit", json!({ "id": id }));
    assert!(api::dispatch(&t, &Actor::User, "check_habit", json!({ "id": id })).is_err());
}

#[test]
fn streaks_are_computed_for_a_given_day() {
    let t = Tudoli::open_in_memory().unwrap();
    let today = chrono::Local::now().date_naive();
    let h = call(&t, "create_habit", json!({ "name": "Read" }));
    let id = h["id"].as_i64().unwrap();
    for back in 0..3 {
        let day = (today - chrono::Duration::days(back))
            .format("%Y-%m-%d")
            .to_string();
        // backfilling before the start date counts as scheduled=false but is allowed
        call(&t, "check_habit", json!({ "id": id, "day": day }));
    }
    let list = call(&t, "list_habits", json!({}));
    assert_eq!(list[0]["total"], 3);
    assert_eq!(
        list[0]["streak"], 3,
        "back-filled days count towards the streak"
    );
    // asking "as of" tomorrow, today is a finished day that was done
    let tomorrow = (today + chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string();
    let list = call(&t, "list_habits", json!({ "today": tomorrow }));
    assert_eq!(list[0]["done_today"], false);
    assert_eq!(list[0]["streak"], 3);
}

#[test]
fn agents_need_permissions_and_habits_are_logged() {
    let t = Tudoli::open_in_memory().unwrap();
    let agent = Actor::Agent("bot".into());
    // new agents may read and create (default policy); the change shows up in the activity log
    let h = api::dispatch(&t, &agent, "create_habit", json!({ "name": "Stretch" })).unwrap();
    assert!(h["id"].as_i64().is_some() || h.get("pending_review").is_some());
    let events = t
        .list_events(&Actor::User, &EventFilter::default())
        .unwrap();
    assert!(events
        .iter()
        .any(|e| e.action.starts_with("habit.") || e.action == "proposal.created"));
}
