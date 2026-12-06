//! One JSON method dispatcher shared by the desktop app (Tauri IPC), the MCP server and the
//! local dev HTTP bridge, so every front end exposes exactly the same operations.

use std::path::Path;

use chrono::NaiveDate;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::models::*;
use crate::service::Tudoli;
use crate::{dates, recurrence};

fn obj(params: &Value) -> Value {
    if params.is_null() {
        json!({})
    } else {
        params.clone()
    }
}

fn whole<T: DeserializeOwned>(params: &Value) -> Result<T> {
    serde_json::from_value(obj(params)).map_err(|e| Error::validation(e.to_string()))
}

fn opt<T: DeserializeOwned>(params: &Value, key: &str) -> Result<Option<T>> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|e| Error::validation(format!("'{key}': {e}"))),
    }
}

fn req<T: DeserializeOwned>(params: &Value, key: &str) -> Result<T> {
    opt(params, key)?.ok_or_else(|| Error::validation(format!("missing parameter '{key}'")))
}

/// Task reference: `ref`, `task` or `id`.
fn task_ref(params: &Value) -> Result<String> {
    for key in ["ref", "task", "id"] {
        match params.get(key) {
            Some(Value::String(s)) if !s.is_empty() => return Ok(s.clone()),
            Some(Value::Number(n)) => return Ok(n.to_string()),
            _ => {}
        }
    }
    Err(Error::validation(
        "missing parameter 'ref' (task reference such as TUD-12)",
    ))
}

fn to_json<T: serde::Serialize>(v: T) -> Result<Value> {
    Ok(serde_json::to_value(v)?)
}

/// All method names understood by [`dispatch`].
pub const METHODS: &[&str] = &[
    "info",
    "list_projects",
    "get_project",
    "list_project_templates",
    "create_project",
    "update_project",
    "delete_project",
    "project_for_path",
    "get_repo_context",
    "read_repo_file",
    "list_statuses",
    "create_status",
    "update_status",
    "delete_status",
    "list_tasks",
    "get_task",
    "create_task",
    "quick_add",
    "update_task",
    "complete_task",
    "reopen_task",
    "delete_task",
    "add_comment",
    "add_reminder",
    "delete_reminder",
    "schedule_task",
    "add_dependency",
    "remove_dependency",
    "create_plan",
    "dispatch_task",
    "plan_with_agent",
    "list_runs",
    "get_run",
    "get_run_log",
    "cancel_run",
    "dispatch_defaults",
    "test_agent_command",
    "claim_task",
    "release_task",
    "claim_next",
    "agent_queue",
    "agenda",
    "get_context",
    "list_tags",
    "update_tag",
    "delete_tag",
    "list_fields",
    "create_field",
    "delete_field",
    "list_views",
    "save_view",
    "delete_view",
    "get_settings",
    "set_setting",
    "list_events",
    "last_seq",
    "plan_day",
    "apply_day_plan",
    "list_habits",
    "create_habit",
    "update_habit",
    "delete_habit",
    "check_habit",
    "uncheck_habit",
    "list_agents",
    "list_proposals",
    "decide_proposal",
    "cancel_run",
    "set_agent_policy",
    "remove_agent",
    "get_default_agent_policy",
    "set_default_agent_policy",
    "parse_quick_add",
    "parse_date",
    "describe_recurrence",
    "export",
    "list_external_links",
    "apply_proofroom_sync",
];

/// Methods that never change anything.
pub const READ_ONLY_METHODS: &[&str] = &[
    "info",
    "list_projects",
    "get_project",
    "list_project_templates",
    "project_for_path",
    "get_repo_context",
    "read_repo_file",
    "list_statuses",
    "list_tasks",
    "get_task",
    "agent_queue",
    "agenda",
    "get_context",
    "list_tags",
    "list_fields",
    "list_views",
    "get_settings",
    "plan_day",
    "list_habits",
    "list_events",
    "last_seq",
    "list_agents",
    "list_proposals",
    "list_runs",
    "get_run",
    "get_run_log",
    "dispatch_defaults",
    "test_agent_command",
    "get_default_agent_policy",
    "parse_quick_add",
    "parse_date",
    "describe_recurrence",
    "export",
];

/// Methods that delete data or change structure/permissions. Voice asks for confirmation
/// before running these; autonomy levels treat them as the most sensitive.
pub const DESTRUCTIVE_METHODS: &[&str] = &[
    "delete_project",
    "delete_status",
    "delete_task",
    "delete_tag",
    "delete_field",
    "delete_view",
    "delete_habit",
    "delete_reminder",
    "decide_proposal",
    "set_agent_policy",
    "remove_agent",
    "set_default_agent_policy",
    "set_setting",
    "apply_proofroom_sync",
];

/// True for every method that can change state (everything not read-only).
pub fn is_mutating(method: &str) -> bool {
    !READ_ONLY_METHODS.contains(&method)
}

pub fn is_destructive(method: &str) -> bool {
    DESTRUCTIVE_METHODS.contains(&method)
}

pub fn dispatch(t: &Tudoli, actor: &Actor, method: &str, params: Value) -> Result<Value> {
    // Agents in `suggest` mode get a "pending review" answer instead of a change.
    if let Some(pending) = t.gate(actor, method, &params)? {
        return Ok(pending);
    }
    dispatch_ungated(t, actor, method, params)
}

/// Like [`dispatch`] but without the suggest-mode gate (used to replay approved proposals).
pub(crate) fn dispatch_ungated(
    t: &Tudoli,
    actor: &Actor,
    method: &str,
    params: Value,
) -> Result<Value> {
    let p = obj(&params);
    match method {
        "info" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "db_path": t.path().map(|p| p.display().to_string()),
            "actor": actor.to_string(),
            "last_seq": t.last_seq()?,
        })),

        // projects
        "list_projects" => {
            to_json(t.list_projects(actor, opt(&p, "include_archived")?.unwrap_or(false))?)
        }
        "get_project" => to_json(t.get_project(actor, &req::<String>(&p, "project")?)?),
        "list_project_templates" => to_json(crate::templates::list()),
        "create_project" => to_json(t.create_project(actor, whole(&p)?)?),
        "update_project" => {
            to_json(t.update_project(actor, &req::<String>(&p, "project")?, whole(&p)?)?)
        }
        "delete_project" => {
            t.delete_project(actor, &req::<String>(&p, "project")?)?;
            Ok(json!({ "deleted": true }))
        }
        "project_for_path" => {
            let path: String = req(&p, "path")?;
            to_json(t.project_for_path(Path::new(&path))?)
        }

        // repository context
        "get_repo_context" => to_json(t.repo_context(actor, &req::<String>(&p, "project")?)?),
        "read_repo_file" => Ok(json!({
            "path": req::<String>(&p, "path")?,
            "content": t.read_repo_file(actor, &req::<String>(&p, "project")?, &req::<String>(&p, "path")?)?
        })),

        // statuses
        "list_statuses" => {
            let project = opt::<String>(&p, "project")?
                .map(|k| t.find_project(&k).map(|p| p.id))
                .transpose()?;
            to_json(t.list_statuses(project)?)
        }
        "create_status" => to_json(t.create_status(actor, whole(&p)?)?),
        "update_status" => to_json(t.update_status(actor, req(&p, "id")?, whole(&p)?)?),
        "delete_status" => {
            t.delete_status(actor, req(&p, "id")?, opt(&p, "replacement")?)?;
            Ok(json!({ "deleted": true }))
        }

        // tasks
        "list_tasks" => to_json(t.list_tasks(actor, &whole(&p)?)?),
        "get_task" => to_json(t.get_task(actor, &task_ref(&p)?)?),
        "create_task" => to_json(t.create_task(actor, whole(&p)?)?),
        "quick_add" => {
            let text: String = req(&p, "text")?;
            let mut extra = p.clone();
            if let Some(o) = extra.as_object_mut() {
                o.remove("text");
                o.insert("title".into(), json!(""));
            }
            to_json(t.quick_add(actor, &text, whole(&extra)?)?)
        }
        "update_task" => to_json(t.update_task(actor, &task_ref(&p)?, whole(&p)?)?),
        "complete_task" => to_json(t.complete_task(actor, &task_ref(&p)?)?),
        "reopen_task" => to_json(t.reopen_task(actor, &task_ref(&p)?)?),
        "delete_task" => to_json(t.delete_task(actor, &task_ref(&p)?)?),
        "add_comment" => {
            to_json(t.add_comment(actor, &task_ref(&p)?, &req::<String>(&p, "body")?)?)
        }
        "add_reminder" => {
            to_json(t.add_reminder(actor, &task_ref(&p)?, &req::<String>(&p, "at")?)?)
        }
        "delete_reminder" => {
            t.delete_reminder(actor, req(&p, "reminder_id")?)?;
            Ok(json!({ "deleted": true }))
        }
        "schedule_task" => {
            let r = task_ref(&p)?;
            let mut patch = TaskPatch::default();
            for (key, slot) in [
                ("due", &mut patch.due),
                ("start", &mut patch.scheduled_start),
                ("end", &mut patch.scheduled_end),
                ("recurrence", &mut patch.recurrence),
            ] {
                if let Some(v) = p.get(key) {
                    *slot = Some(v.as_str().map(str::to_string));
                }
            }
            if let Some(min) = opt::<i64>(&p, "duration_min")? {
                let start: String = p
                    .get("start")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| Error::validation("'duration_min' requires 'start'"))?;
                let at = dates::parse(&start)?.at + chrono::Duration::minutes(min);
                patch.scheduled_end = Some(Some(crate::db::ts(at)));
            }
            let task = t.update_task(actor, &r, patch)?;
            let reminder = opt::<String>(&p, "remind")?
                .map(|at| t.add_reminder(actor, &r, &at))
                .transpose()?;
            Ok(json!({ "task": task, "reminder": reminder }))
        }

        // dependencies & plans
        "add_dependency" => {
            to_json(t.add_dependency(actor, &task_ref(&p)?, &req::<String>(&p, "blocked_by")?)?)
        }
        "remove_dependency" => to_json(t.remove_dependency(
            actor,
            &task_ref(&p)?,
            &req::<String>(&p, "blocked_by")?,
        )?),
        "create_plan" => to_json(t.create_plan(actor, whole(&p)?)?),

        // agent queue
        "claim_task" => to_json(t.claim_task(actor, &task_ref(&p)?)?),
        "release_task" => to_json(t.release_task(
            actor,
            &task_ref(&p)?,
            opt(&p, "keep_status")?.unwrap_or(false),
        )?),
        "claim_next" => to_json(t.claim_next(
            actor,
            &whole(&p)?,
            opt(&p, "include_unassigned")?.unwrap_or(false),
        )?),
        "agent_queue" => to_json(t.agent_queue(
            actor,
            &whole(&p)?,
            opt(&p, "include_unassigned")?.unwrap_or(false),
        )?),

        // planning
        "agenda" => {
            let from = opt::<String>(&p, "from")?
                .map(|s| {
                    NaiveDate::parse_from_str(&s, "%Y-%m-%d").or_else(|_| {
                        dates::parse(&s).map(|d| d.at.with_timezone(&chrono::Local).date_naive())
                    })
                })
                .transpose()?;
            let project: Option<String> = opt(&p, "project")?;
            to_json(t.agenda(
                actor,
                from,
                opt(&p, "days")?.unwrap_or(7),
                project.as_deref(),
            )?)
        }
        "get_context" => {
            let project: Option<String> = opt(&p, "project")?;
            to_json(t.context(actor, project.as_deref())?)
        }

        // tags, fields, views
        "list_tags" => to_json(t.list_tags(actor)?),
        "update_tag" => {
            let color = p.get("color").map(|c| c.as_str().map(str::to_string));
            t.update_tag(
                actor,
                &req::<String>(&p, "name")?,
                opt::<String>(&p, "new_name")?.as_deref(),
                color,
            )?;
            Ok(json!({ "updated": true }))
        }
        "delete_tag" => {
            t.delete_tag(actor, &req::<String>(&p, "name")?)?;
            Ok(json!({ "deleted": true }))
        }
        "list_fields" => {
            let project = opt::<String>(&p, "project")?
                .map(|k| t.find_project(&k).map(|p| p.id))
                .transpose()?;
            to_json(t.list_field_defs(project)?)
        }
        "create_field" => to_json(t.create_field_def(actor, whole(&p)?)?),
        "delete_field" => {
            t.delete_field_def(actor, req(&p, "id")?)?;
            Ok(json!({ "deleted": true }))
        }
        "list_views" => to_json(t.list_views(actor)?),
        "save_view" => to_json(t.save_view(actor, whole(&p)?)?),
        "delete_view" => {
            t.delete_view(actor, req(&p, "id")?)?;
            Ok(json!({ "deleted": true }))
        }

        // settings & audit
        "get_settings" => to_json(t.all_settings()?),
        "set_setting" => {
            t.set_setting(
                actor,
                &req::<String>(&p, "key")?,
                p.get("value").cloned().unwrap_or(Value::Null),
            )?;
            Ok(json!({ "ok": true }))
        }
        "list_events" => to_json(t.list_events(actor, &whole(&p)?)?),
        "last_seq" => Ok(json!(t.last_seq()?)),

        // agent dispatch (user only; enforced in the service)
        "dispatch_task" => to_json(t.start_run(actor, whole(&p)?)?),
        "plan_day" => to_json(t.plan_day(actor, whole(&p)?)?),
        "apply_day_plan" => to_json(t.apply_day_plan(actor, whole(&p)?)?),
        "list_habits" => {
            let today = match opt::<String>(&p, "today")? {
                Some(d) => Some(
                    chrono::NaiveDate::parse_from_str(&d, "%Y-%m-%d")
                        .map_err(|_| Error::validation("today must be YYYY-MM-DD"))?,
                ),
                None => None,
            };
            to_json(t.list_habits(actor, opt(&p, "include_archived")?.unwrap_or(false), today)?)
        }
        "create_habit" => to_json(t.create_habit(actor, whole(&p)?)?),
        "update_habit" => to_json(t.update_habit(actor, req(&p, "id")?, whole(&p)?)?),
        "delete_habit" => {
            t.delete_habit(actor, req(&p, "id")?)?;
            Ok(json!({ "deleted": true }))
        }
        "check_habit" => to_json(t.check_habit(
            actor,
            req(&p, "id")?,
            opt::<String>(&p, "day")?.as_deref(),
            opt(&p, "note")?,
        )?),
        "uncheck_habit" => {
            to_json(t.uncheck_habit(actor, req(&p, "id")?, opt::<String>(&p, "day")?.as_deref())?)
        }
        "plan_with_agent" => to_json(t.plan_with_agent(actor, whole(&p)?)?),
        "list_runs" => to_json(t.list_runs(actor, &whole(&p)?)?),
        "get_run" => {
            if let Actor::Agent(name) = actor {
                return Err(Error::PermissionDenied {
                    agent: name.clone(),
                    action: "read runs".into(),
                });
            }
            to_json(t.get_run(req(&p, "id")?)?)
        }
        "get_run_log" => {
            to_json(t.run_log(actor, req(&p, "id")?, opt(&p, "tail")?.unwrap_or(200))?)
        }
        "cancel_run" => {
            to_json(t.cancel_run(actor, req(&p, "id")?, opt(&p, "force")?.unwrap_or(false))?)
        }
        "dispatch_defaults" => to_json(t.dispatch_defaults()),
        "test_agent_command" => Ok(json!({
            "ok": true,
            "detail": t.test_agent_command(
                actor,
                &opt::<String>(&p, "agent")?.unwrap_or_default(),
                opt::<String>(&p, "command")?.as_deref(),
            )?
        })),

        // review inbox
        "list_proposals" => to_json(t.list_proposals(actor, &whole(&p)?)?),
        "decide_proposal" => to_json(t.decide_proposal(
            actor,
            req(&p, "id")?,
            opt(&p, "approve")?.unwrap_or(true),
            opt::<String>(&p, "note")?,
        )?),

        // agents
        "list_agents" => to_json(t.list_agents()?),
        "set_agent_policy" => {
            let policy: Option<AgentPolicy> = opt(&p, "policy")?;
            to_json(t.set_agent_policy(actor, &req::<String>(&p, "name")?, policy)?)
        }
        "remove_agent" => {
            t.remove_agent(actor, &req::<String>(&p, "name")?)?;
            Ok(json!({ "removed": true }))
        }
        "get_default_agent_policy" => to_json(t.default_agent_policy()?),
        "set_default_agent_policy" => {
            to_json(t.set_default_agent_policy(actor, req(&p, "policy")?)?)
        }

        // helpers
        "parse_quick_add" => to_json(t.parse_quick_add(&req::<String>(&p, "text")?)),
        "parse_date" => to_json(dates::parse(&req::<String>(&p, "text")?)?),
        "describe_recurrence" => {
            let rule = recurrence::normalize(&req::<String>(&p, "rule")?)?;
            Ok(json!({ "rule": rule, "text": recurrence::describe(&rule) }))
        }
        "export" => t.export(),

        // integrations
        "list_external_links" => to_json(t.list_external_links(&whole(&p)?)?),
        "apply_proofroom_sync" => to_json(t.apply_proofroom_sync(actor, &whole(&p)?)?),

        other => Err(Error::validation(format!("unknown method '{other}'"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_method_is_classified() {
        for m in READ_ONLY_METHODS {
            assert!(
                METHODS.contains(m),
                "read-only list names unknown method {m}"
            );
        }
        for m in DESTRUCTIVE_METHODS {
            assert!(
                METHODS.contains(m),
                "destructive list names unknown method {m}"
            );
            assert!(
                is_mutating(m),
                "{m} cannot be both read-only and destructive"
            );
        }
        // Mutating methods are everything else; make sure the lists are not stale.
        let mutating = METHODS.iter().filter(|m| is_mutating(m)).count();
        assert_eq!(mutating + READ_ONLY_METHODS.len(), METHODS.len());
    }

    #[test]
    fn unknown_read_methods_are_treated_as_mutating() {
        assert!(is_mutating("something_new"));
        assert!(!is_mutating("list_tasks"));
        assert!(is_destructive("delete_task"));
    }
}
