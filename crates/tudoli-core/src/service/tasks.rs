use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde_json::{json, Map, Value};

use super::{in_tx, Tudoli};
use crate::db::{self, ts};
use crate::error::{Error, Result};
use crate::models::{
    Actor, AgendaDay, Capability, Comment, CompleteResult, DueReminder, Event, FieldKind, NewTask,
    Priority, ProjectContext, Reminder, SortKey, StatusCategory, Task, TaskDetail, TaskFilter,
    TaskPatch,
};
use crate::{dates, quickadd, recurrence};

/// SQL predicate: task `t` still has at least one unresolved blocker.
const IS_BLOCKED_SQL: &str =
    "EXISTS (SELECT 1 FROM task_deps d JOIN tasks b ON b.id = d.blocked_by_id
         JOIN statuses bs ON bs.id = b.status_id
         WHERE d.task_id = t.id AND bs.category IN ('todo', 'in_progress'))";

pub(crate) const TASK_SELECT: &str = "
    SELECT t.*, p.key AS project_key, s.name AS status_name, s.category AS status_category,
      (SELECT COUNT(*) FROM tasks c WHERE c.parent_id = t.id) AS subtasks_total,
      (SELECT COUNT(*) FROM tasks c JOIN statuses cs ON cs.id = c.status_id
         WHERE c.parent_id = t.id AND cs.category IN ('done', 'cancelled')) AS subtasks_done,
      (SELECT json_group_array(name) FROM (
         SELECT g.name FROM task_tags tt JOIN tags g ON g.id = tt.tag_id
         WHERE tt.task_id = t.id ORDER BY g.name COLLATE NOCASE)) AS tag_list,
      (SELECT json_group_object(fd.name, json(fv.value)) FROM field_values fv
         JOIN field_defs fd ON fd.id = fv.field_id WHERE fv.task_id = t.id) AS field_map,
      (SELECT json_group_array(bp.key || '-' || b.number)
         FROM task_deps d JOIN tasks b ON b.id = d.blocked_by_id
         JOIN projects bp ON bp.id = b.project_id
         JOIN statuses bs ON bs.id = b.status_id
         WHERE d.task_id = t.id AND bs.category IN ('todo', 'in_progress')) AS blocker_list
    FROM tasks t
    JOIN projects p ON p.id = t.project_id
    JOIN statuses s ON s.id = t.status_id";

fn task_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let key: String = row.get("project_key")?;
    let number: i64 = row.get("number")?;
    let links: String = row.get("links")?;
    let tags: Option<String> = row.get("tag_list")?;
    let fields: Option<String> = row.get("field_map")?;
    let category: String = row.get("status_category")?;
    let blocker_list: Option<String> = row.get("blocker_list")?;
    let blocked_by: Vec<String> = blocker_list
        .and_then(|l| serde_json::from_str(&l).ok())
        .unwrap_or_default();
    Ok(Task {
        id: row.get("id")?,
        reference: format!("{key}-{number}"),
        project_id: row.get("project_id")?,
        project_key: key,
        number,
        title: row.get("title")?,
        description: row.get("description")?,
        status_id: row.get("status_id")?,
        status: row.get("status_name")?,
        category: category.parse().unwrap_or(StatusCategory::Todo),
        priority: Priority::from_i64(row.get("priority")?),
        parent_id: row.get("parent_id")?,
        due_at: db::parse_ts_opt(row.get("due_at")?),
        due_all_day: row.get("due_all_day")?,
        scheduled_start: db::parse_ts_opt(row.get("scheduled_start")?),
        scheduled_end: db::parse_ts_opt(row.get("scheduled_end")?),
        estimate_min: row.get("estimate_min")?,
        assignee: row.get("assignee")?,
        claimed_by: row.get("claimed_by")?,
        claimed_at: db::parse_ts_opt(row.get("claimed_at")?),
        recurrence: row.get("recurrence")?,
        links: serde_json::from_str(&links).unwrap_or_default(),
        tags: tags
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default(),
        fields: fields
            .and_then(|f| serde_json::from_str::<BTreeMap<String, Value>>(&f).ok())
            .unwrap_or_default(),
        blocked: !blocked_by.is_empty(),
        blocked_by,
        position: row.get("position")?,
        subtasks_total: row.get("subtasks_total")?,
        subtasks_done: row.get("subtasks_done")?,
        created_by: row.get("created_by")?,
        updated_by: row.get("updated_by")?,
        created_at: db::parse_ts(&row.get::<_, String>("created_at")?),
        updated_at: db::parse_ts(&row.get::<_, String>("updated_at")?),
        completed_at: db::parse_ts_opt(row.get("completed_at")?),
    })
}

/// Normalize an assignee: `me`, `agent:<name>`, `agent:*`; a bare name means an agent.
pub fn normalize_assignee(input: &str) -> Result<Option<String>> {
    let s = input.trim();
    match s.to_ascii_lowercase().as_str() {
        "" | "none" | "nobody" | "unassigned" => Ok(None),
        "me" | "user" => Ok(Some("me".into())),
        "agent" | "agents" | "agent:*" | "*" | "any" | "ai" => Ok(Some("agent:*".into())),
        _ => {
            let name = s.strip_prefix("agent:").unwrap_or(s);
            crate::models::validate_agent_name(name)?;
            Ok(Some(format!("agent:{name}")))
        }
    }
}

fn normalize_tag(t: &str) -> Option<String> {
    let t = t.trim().trim_start_matches('#').trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn parse_date_opt(s: Option<&str>) -> Result<Option<dates::ParsedDate>> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(dates::parse)
        .transpose()
}

fn local_day_start(date: NaiveDate) -> DateTime<Utc> {
    date.and_hms_opt(0, 0, 0)
        .and_then(|n| n.and_local_timezone(Local).earliest())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_default()
}

impl Tudoli {
    // ---- lookup ---------------------------------------------------------------------------

    /// Resolve `KEY-N`, `#id` or `id` to a task id.
    pub fn resolve_task(&self, reference: &str) -> Result<i64> {
        let r = reference.trim().trim_start_matches('#');
        let found: Option<i64> = if let Ok(id) = r.parse::<i64>() {
            self.conn
                .query_row("SELECT id FROM tasks WHERE id = ?1", [id], |row| row.get(0))
                .optional()?
        } else if let Some((key, num)) = r.rsplit_once('-') {
            let num: i64 = num
                .parse()
                .map_err(|_| Error::validation(format!("invalid task reference '{reference}'")))?;
            self.conn
                .query_row(
                    "SELECT t.id FROM tasks t JOIN projects p ON p.id = t.project_id
                     WHERE p.key = ?1 COLLATE NOCASE AND t.number = ?2",
                    params![key, num],
                    |row| row.get(0),
                )
                .optional()?
        } else {
            return Err(Error::validation(format!(
                "invalid task reference '{reference}' (expected e.g. TUD-12 or 34)"
            )));
        };
        found.ok_or_else(|| Error::not_found(format!("task '{reference}'")))
    }

    pub(crate) fn task_by_id(&self, id: i64) -> Result<Task> {
        self.conn
            .query_row(
                &format!("{TASK_SELECT} WHERE t.id = ?1"),
                [id],
                task_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("task #{id}")))
    }

    pub(crate) fn query_tasks(
        &self,
        where_sql: &str,
        args: Vec<SqlValue>,
        order: &str,
    ) -> Result<Vec<Task>> {
        let sql = format!("{TASK_SELECT} WHERE {where_sql} ORDER BY {order}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), task_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn list_tasks(&self, actor: &Actor, filter: &TaskFilter) -> Result<Vec<Task>> {
        self.authorize(actor, Capability::Read, None)?;
        let mut clauses: Vec<String> = vec!["1 = 1".into()];
        let mut args: Vec<SqlValue> = Vec::new();
        let mut push = |clause: String, mut values: Vec<SqlValue>| {
            clauses.push(clause);
            args.append(&mut values);
        };
        let placeholders = |n: usize| vec!["?"; n].join(", ");

        if let Some(p) = filter.project.as_deref().filter(|p| !p.is_empty()) {
            let project = self.find_project(p)?;
            push("t.project_id = ?".into(), vec![project.id.into()]);
        }
        if let Some(scope) = self.scope_for(actor)? {
            push(
                format!("p.key COLLATE NOCASE IN ({})", placeholders(scope.len())),
                scope.into_iter().map(SqlValue::from).collect(),
            );
        }
        if !filter.status.is_empty() {
            push(
                format!("lower(s.name) IN ({})", placeholders(filter.status.len())),
                filter
                    .status
                    .iter()
                    .map(|s| SqlValue::from(s.trim().to_lowercase()))
                    .collect(),
            );
        }
        if !filter.category.is_empty() {
            push(
                format!("s.category IN ({})", placeholders(filter.category.len())),
                filter
                    .category
                    .iter()
                    .map(|c| SqlValue::from(c.as_str().to_string()))
                    .collect(),
            );
        } else if !filter.include_closed
            && filter.status.is_empty()
            && filter.completed_after.is_none()
        {
            push("s.category IN ('todo', 'in_progress')".into(), vec![]);
        }
        if !filter.priority.is_empty() {
            push(
                format!("t.priority IN ({})", placeholders(filter.priority.len())),
                filter
                    .priority
                    .iter()
                    .map(|p| SqlValue::from(*p as i64))
                    .collect(),
            );
        }
        if let Some(min) = filter.min_priority {
            push("t.priority >= ?".into(), vec![(min as i64).into()]);
        }
        for tag in filter.tags.iter().filter_map(|t| normalize_tag(t)) {
            push(
                "EXISTS (SELECT 1 FROM task_tags tt JOIN tags g ON g.id = tt.tag_id
                   WHERE tt.task_id = t.id AND g.name = ? COLLATE NOCASE)"
                    .into(),
                vec![tag.into()],
            );
        }
        if let Some(a) = filter.assignee.as_deref().filter(|a| !a.is_empty()) {
            match normalize_assignee(a)? {
                None => push("t.assignee IS NULL".into(), vec![]),
                Some(ref s) if s == "agent:*" => push("t.assignee LIKE 'agent:%'".into(), vec![]),
                Some(s) => push("t.assignee = ?".into(), vec![s.into()]),
            }
        }
        if let Some(c) = filter.claimed_by.as_deref().filter(|c| !c.is_empty()) {
            match c.trim().to_ascii_lowercase().as_str() {
                "none" => push("t.claimed_by IS NULL".into(), vec![]),
                "any" | "*" | "agent:*" => push("t.claimed_by IS NOT NULL".into(), vec![]),
                _ => {
                    let actor: Actor = c.parse()?;
                    push("t.claimed_by = ?".into(), vec![actor.to_string().into()]);
                }
            }
        }
        if let Some(d) = parse_date_opt(filter.due_before.as_deref())? {
            let bound = if d.all_day {
                d.at + Duration::days(1)
            } else {
                d.at + Duration::seconds(1)
            };
            push("t.due_at < ?".into(), vec![ts(bound).into()]);
        }
        if let Some(d) = parse_date_opt(filter.due_after.as_deref())? {
            push("t.due_at >= ?".into(), vec![ts(d.at).into()]);
        }
        match filter.has_due {
            Some(true) => push("t.due_at IS NOT NULL".into(), vec![]),
            Some(false) => push("t.due_at IS NULL".into(), vec![]),
            None => {}
        }
        if let Some(d) = parse_date_opt(filter.scheduled_from.as_deref())? {
            push(
                "t.scheduled_start IS NOT NULL AND COALESCE(t.scheduled_end, t.scheduled_start) >= ?"
                    .into(),
                vec![ts(d.at).into()],
            );
        }
        if let Some(d) = parse_date_opt(filter.scheduled_to.as_deref())? {
            let bound = if d.all_day {
                d.at + Duration::days(1)
            } else {
                d.at
            };
            push(
                "t.scheduled_start IS NOT NULL AND t.scheduled_start < ?".into(),
                vec![ts(bound).into()],
            );
        }
        if let Some(q) = filter
            .search
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
        {
            let like = format!("%{}%", q.replace('%', "\\%").replace('_', "\\_"));
            push(
                "(t.title LIKE ?1x ESCAPE '\\' OR t.description LIKE ?1x ESCAPE '\\'
                  OR (p.key || '-' || t.number) LIKE ?1x ESCAPE '\\')"
                    .replace("?1x", "?"),
                vec![like.clone().into(), like.clone().into(), like.into()],
            );
        }
        if let Some(parent) = filter.parent.as_deref().filter(|p| !p.is_empty()) {
            let pid = self.resolve_task(parent)?;
            push("t.parent_id = ?".into(), vec![pid.into()]);
        }
        if filter.top_level {
            push("t.parent_id IS NULL".into(), vec![]);
        }
        match filter.blocked {
            Some(true) => push(IS_BLOCKED_SQL.into(), vec![]),
            Some(false) => push(format!("NOT {IS_BLOCKED_SQL}"), vec![]),
            None => {}
        }
        if let Some(d) = parse_date_opt(filter.completed_after.as_deref())? {
            push("t.completed_at >= ?".into(), vec![ts(d.at).into()]);
        }

        let order = match filter.sort {
            SortKey::Manual => "t.position, t.id",
            SortKey::Priority => "t.priority DESC, t.due_at IS NULL, t.due_at, t.position, t.id",
            SortKey::Due => "t.due_at IS NULL, t.due_at, t.priority DESC, t.position, t.id",
            SortKey::Created => "t.created_at DESC, t.id DESC",
            SortKey::Updated => "t.updated_at DESC, t.id DESC",
            SortKey::Title => "t.title COLLATE NOCASE, t.id",
        };
        let mut order = order.to_string();
        if let Some(limit) = filter.limit.filter(|l| *l > 0) {
            order.push_str(&format!(" LIMIT {limit}"));
        }
        self.query_tasks(&clauses.join(" AND "), args, &order)
    }

    pub fn get_task(&self, actor: &Actor, reference: &str) -> Result<TaskDetail> {
        let id = self.resolve_task(reference)?;
        let task = self.task_by_id(id)?;
        self.authorize(actor, Capability::Read, Some(task.project_id))?;
        let parent = task.parent_id.map(|p| self.task_by_id(p)).transpose()?;
        let subtasks = self.query_tasks("t.parent_id = ?", vec![id.into()], "t.position, t.id")?;
        let comments = {
            let mut stmt = self
                .conn
                .prepare("SELECT * FROM comments WHERE task_id = ?1 ORDER BY created_at, id")?;
            let rows = stmt.query_map([id], |r| {
                Ok(Comment {
                    id: r.get("id")?,
                    task_id: r.get("task_id")?,
                    author: r.get("author")?,
                    body: r.get("body")?,
                    created_at: db::parse_ts(&r.get::<_, String>("created_at")?),
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let blockers = self.query_tasks(
            "t.id IN (SELECT blocked_by_id FROM task_deps WHERE task_id = ?)",
            vec![id.into()],
            "t.position, t.id",
        )?;
        let blocking = self.query_tasks(
            "t.id IN (SELECT task_id FROM task_deps WHERE blocked_by_id = ?)",
            vec![id.into()],
            "t.position, t.id",
        )?;
        let reminders = self.reminders_for(id)?;
        let history = {
            let mut stmt = self.conn.prepare(
                "SELECT * FROM events WHERE entity = 'task' AND entity_id = ?1 ORDER BY seq DESC LIMIT 50",
            )?;
            let rows = stmt.query_map([id], Tudoli::event_from_row)?;
            rows.collect::<rusqlite::Result<Vec<Event>>>()?
        };
        Ok(TaskDetail {
            task,
            parent,
            subtasks,
            blockers,
            blocking,
            comments,
            reminders,
            history,
        })
    }

    // ---- create ---------------------------------------------------------------------------

    /// Parse quick-add text and create the task. Explicit fields in `extra` win over tokens.
    pub fn quick_add(&self, actor: &Actor, text: &str, extra: NewTask) -> Result<Task> {
        let qa = quickadd::parse(text);
        let mut tags = qa.tags;
        for t in extra.tags {
            if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                tags.push(t);
            }
        }
        let input = NewTask {
            title: if qa.title.is_empty() {
                text.trim().to_string()
            } else {
                qa.title
            },
            project: extra.project.or(qa.project),
            priority: extra.priority.or(qa.priority),
            due: extra.due.or(qa.due),
            assignee: extra.assignee.or(qa.assignee),
            recurrence: extra.recurrence.or(qa.recurrence),
            tags,
            ..extra
        };
        self.create_task(actor, input)
    }

    pub fn create_task(&self, actor: &Actor, input: NewTask) -> Result<Task> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(Error::validation("task title is required"));
        }
        let parent = match input.parent.as_deref().filter(|p| !p.trim().is_empty()) {
            Some(p) => Some(self.task_by_id(self.resolve_task(p)?)?),
            None => None,
        };
        let project = match (
            &parent,
            input.project.as_deref().filter(|p| !p.trim().is_empty()),
        ) {
            (Some(parent), _) => self.project_by_id(parent.project_id)?,
            (None, Some(p)) => self.find_project(p)?,
            (None, None) => self.inbox()?,
        };
        self.authorize(actor, Capability::Create, Some(project.id))?;
        let schedules = input.due.is_some()
            || input.scheduled_start.is_some()
            || input.recurrence.is_some()
            || !input.reminders.is_empty();
        if schedules {
            self.authorize(actor, Capability::Schedule, Some(project.id))?;
        }

        let status = match input.status.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(s) => self.find_status(project.id, s)?,
            None => self.default_status(project.id, StatusCategory::Todo)?,
        };
        let due = parse_date_opt(input.due.as_deref())?;
        let start = parse_date_opt(input.scheduled_start.as_deref())?;
        let end = parse_date_opt(input.scheduled_end.as_deref())?;
        validate_schedule(start.map(|d| d.at), end.map(|d| d.at))?;
        let assignee = match input.assignee.as_deref() {
            Some(a) => normalize_assignee(a)?,
            None => None,
        };
        let rule = input
            .recurrence
            .as_deref()
            .filter(|r| !r.trim().is_empty())
            .map(recurrence::normalize)
            .transpose()?;
        let reminders = input
            .reminders
            .iter()
            .map(|r| dates::parse(r).map(|d| d.at))
            .collect::<Result<Vec<_>>>()?;
        if let Some(est) = input.estimate_min {
            if est < 0 {
                return Err(Error::validation("estimate must be positive"));
            }
        }

        in_tx(&self.conn, || {
            let now = ts(Utc::now());
            let number: i64 = self.conn.query_row(
                "UPDATE projects SET next_number = next_number + 1 WHERE id = ?1 RETURNING next_number - 1",
                [project.id],
                |r| r.get(0),
            )?;
            let position = match input.position {
                Some(p) => p,
                None => self.conn.query_row(
                    "SELECT COALESCE(MAX(position), 0) + 1 FROM tasks WHERE project_id = ?1",
                    [project.id],
                    |r| r.get(0),
                )?,
            };
            let completed_at = status.category.is_closed().then(|| now.clone());
            self.conn.execute(
                "INSERT INTO tasks (project_id, number, title, description, status_id, priority, parent_id,
                    due_at, due_all_day, scheduled_start, scheduled_end, estimate_min, assignee, recurrence,
                    links, position, created_by, updated_by, created_at, updated_at, completed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?17, ?18, ?18, ?19)",
                params![
                    project.id,
                    number,
                    title,
                    input.description.as_deref().unwrap_or("").trim(),
                    status.id,
                    input.priority.unwrap_or_default() as i64,
                    parent.as_ref().map(|p| p.id),
                    due.map(|d| ts(d.at)),
                    due.is_some_and(|d| d.all_day),
                    start.map(|d| ts(d.at)),
                    end.map(|d| ts(d.at)),
                    input.estimate_min,
                    assignee,
                    rule,
                    serde_json::to_string(&clean_links(&input.links))?,
                    position,
                    actor.to_string(),
                    now,
                    completed_at,
                ],
            )?;
            let id = self.conn.last_insert_rowid();
            self.set_tags(id, &input.tags)?;
            self.set_fields(id, project.id, &input.fields)?;
            for blocker in &input.blocked_by {
                let blocker_id = self.resolve_task(blocker)?;
                self.insert_dep(id, blocker_id)?;
            }
            for at in &reminders {
                self.conn.execute(
                    "INSERT INTO reminders (task_id, remind_at) VALUES (?1, ?2)",
                    params![id, ts(*at)],
                )?;
            }
            let task = self.task_by_id(id)?;
            self.emit(
                actor,
                "task.created",
                "task",
                Some(id),
                format!("Created {} \"{}\"", task.reference, task.title),
                json!({ "ref": task.reference }),
            )?;
            Ok(task)
        })
    }

    // ---- update ---------------------------------------------------------------------------

    pub fn update_task(&self, actor: &Actor, reference: &str, patch: TaskPatch) -> Result<Task> {
        let id = self.resolve_task(reference)?;
        let before = self.task_by_id(id)?;
        self.authorize(actor, Capability::Update, Some(before.project_id))?;
        let schedules = patch.due.is_some()
            || patch.scheduled_start.is_some()
            || patch.scheduled_end.is_some()
            || patch.recurrence.is_some();
        if schedules {
            self.authorize(actor, Capability::Schedule, Some(before.project_id))?;
        }
        if patch.is_empty() {
            return Ok(before);
        }
        in_tx(&self.conn, || {
            let after = self.apply_patch(actor, &before, patch)?;
            Ok(after)
        })
    }

    fn apply_patch(&self, actor: &Actor, before: &Task, patch: TaskPatch) -> Result<Task> {
        let id = before.id;
        let set = |col: &str, v: SqlValue| -> Result<()> {
            self.conn.execute(
                &format!("UPDATE tasks SET {col} = ?1 WHERE id = ?2"),
                params![v, id],
            )?;
            Ok(())
        };
        let opt = |v: Option<String>| v.map_or(SqlValue::Null, SqlValue::from);

        let mut project_id = before.project_id;
        if let Some(p) = patch.project.as_deref().filter(|p| !p.trim().is_empty()) {
            let target = self.find_project(p)?;
            if target.id != before.project_id {
                self.authorize(actor, Capability::Update, Some(target.id))?;
                self.move_to_project(id, target.id)?;
                project_id = target.id;
            }
        }
        if let Some(title) = patch.title {
            let title = title.trim().to_string();
            if title.is_empty() {
                return Err(Error::validation("task title cannot be empty"));
            }
            set("title", title.into())?;
        }
        if let Some(desc) = patch.description {
            set("description", desc.trim_end().to_string().into())?;
        }
        if let Some(p) = patch.priority {
            set("priority", (p as i64).into())?;
        }
        if let Some(parent) = patch.parent {
            match parent.as_deref().filter(|p| !p.trim().is_empty()) {
                None => set("parent_id", SqlValue::Null)?,
                Some(p) => {
                    let pid = self.resolve_task(p)?;
                    if pid == id || self.is_descendant(pid, id)? {
                        return Err(Error::validation("a task cannot be its own ancestor"));
                    }
                    let parent = self.task_by_id(pid)?;
                    if parent.project_id != project_id {
                        self.move_to_project(id, parent.project_id)?;
                        project_id = parent.project_id;
                    }
                    set("parent_id", pid.into())?;
                }
            }
        }
        if let Some(due) = patch.due {
            match parse_date_opt(due.as_deref())? {
                Some(d) => {
                    set("due_at", ts(d.at).into())?;
                    set("due_all_day", (d.all_day as i64).into())?;
                }
                None => {
                    set("due_at", SqlValue::Null)?;
                    set("due_all_day", 0.into())?;
                }
            }
        }
        let start = match patch.scheduled_start {
            Some(v) => Some(parse_date_opt(v.as_deref())?.map(|d| d.at)),
            None => None,
        };
        let end = match patch.scheduled_end {
            Some(v) => Some(parse_date_opt(v.as_deref())?.map(|d| d.at)),
            None => None,
        };
        if start.is_some() || end.is_some() {
            let new_start = start.unwrap_or(before.scheduled_start);
            let mut new_end = end.unwrap_or(before.scheduled_end);
            // Moving a block keeps its duration.
            if let (Some(Some(s)), None, Some(old_s), Some(old_e)) =
                (start, end, before.scheduled_start, before.scheduled_end)
            {
                new_end = Some(s + (old_e - old_s));
            }
            if new_start.is_none() {
                new_end = None;
            }
            validate_schedule(new_start, new_end)?;
            set("scheduled_start", opt(new_start.map(ts)))?;
            set("scheduled_end", opt(new_end.map(ts)))?;
        }
        if let Some(est) = patch.estimate_min {
            set("estimate_min", est.map_or(SqlValue::Null, SqlValue::from))?;
        }
        if let Some(a) = patch.assignee {
            let a = match a.as_deref() {
                Some(a) => normalize_assignee(a)?,
                None => None,
            };
            set("assignee", opt(a))?;
        }
        if let Some(r) = patch.recurrence {
            let rule = r
                .as_deref()
                .filter(|r| !r.trim().is_empty())
                .map(recurrence::normalize)
                .transpose()?;
            set("recurrence", opt(rule))?;
        }
        if let Some(tags) = &patch.tags {
            self.set_tags(id, tags)?;
        }
        if !patch.add_tags.is_empty() {
            let mut tags = self.task_by_id(id)?.tags;
            tags.extend(patch.add_tags.iter().cloned());
            self.set_tags(id, &tags)?;
        }
        if !patch.remove_tags.is_empty() {
            let tags: Vec<String> = self
                .task_by_id(id)?
                .tags
                .into_iter()
                .filter(|t| {
                    !patch
                        .remove_tags
                        .iter()
                        .any(|r| normalize_tag(r).is_some_and(|r| r.eq_ignore_ascii_case(t)))
                })
                .collect();
            self.set_tags(id, &tags)?;
        }
        for blocker in &patch.add_blocked_by {
            let blocker_id = self.resolve_task(blocker)?;
            self.insert_dep(id, blocker_id)?;
        }
        for blocker in &patch.remove_blocked_by {
            let blocker_id = self.resolve_task(blocker)?;
            self.conn.execute(
                "DELETE FROM task_deps WHERE task_id = ?1 AND blocked_by_id = ?2",
                params![id, blocker_id],
            )?;
        }
        if patch.links.is_some() || !patch.add_links.is_empty() {
            let mut links = patch.links.clone().unwrap_or_else(|| before.links.clone());
            links.extend(patch.add_links.iter().cloned());
            set("links", serde_json::to_string(&clean_links(&links))?.into())?;
        }
        if !patch.fields.is_empty() {
            self.set_fields(id, project_id, &patch.fields)?;
        }
        if let Some(pos) = patch.position {
            set("position", pos.into())?;
        }
        let mut next = None;
        if let Some(status) = patch.status.as_deref().filter(|s| !s.trim().is_empty()) {
            let mut status = self.find_status(project_id, status)?;
            // Agents that need review cannot mark work done by editing the status either.
            let mut review_requested = false;
            if status.category == StatusCategory::Done
                && !before.category.is_closed()
                && self.needs_review(actor)?
            {
                if let Some(review) = self.review_status(project_id)? {
                    status = review;
                    review_requested = true;
                }
            }
            if status.id != before.status_id {
                self.set_status(id, &status)?;
                if review_requested {
                    self.record_review(actor, id)?;
                }
                if status.category == StatusCategory::Done && !before.category.is_closed() {
                    next = self.spawn_next_occurrence(actor, &self.task_by_id(id)?)?;
                }
                if status.category.is_closed() && !before.category.is_closed() {
                    self.emit_unblocked(actor, id)?;
                }
            }
        }
        self.conn.execute(
            "UPDATE tasks SET updated_at = ?1, updated_by = ?2 WHERE id = ?3",
            params![ts(Utc::now()), actor.to_string(), id],
        )?;
        let after = self.task_by_id(id)?;
        let changes = diff(before, &after);
        if !changes.is_empty() {
            let fields: Vec<&str> = changes.keys().map(String::as_str).collect();
            let summary = if let Some(Value::Array(st)) = changes.get("status") {
                format!(
                    "{}: {} → {}",
                    after.reference,
                    st[0].as_str().unwrap_or_default(),
                    st[1].as_str().unwrap_or_default()
                )
            } else {
                format!("Updated {} ({})", after.reference, fields.join(", "))
            };
            let mut data = Value::Object(changes);
            if let Some(n) = &next {
                data["next"] = json!(n.reference);
            }
            self.emit(actor, "task.updated", "task", Some(id), summary, data)?;
        }
        Ok(after)
    }

    pub(crate) fn set_status(&self, id: i64, status: &crate::models::Status) -> Result<()> {
        let completed = status.category.is_closed().then(|| ts(Utc::now()));
        self.conn.execute(
            "UPDATE tasks SET status_id = ?1,
               completed_at = CASE WHEN ?2 IS NULL THEN NULL ELSE COALESCE(completed_at, ?2) END
             WHERE id = ?3",
            params![status.id, completed, id],
        )?;
        Ok(())
    }

    fn is_descendant(&self, candidate: i64, ancestor: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "WITH RECURSIVE sub(id) AS (
                SELECT id FROM tasks WHERE parent_id = ?1
                UNION SELECT t.id FROM tasks t JOIN sub ON t.parent_id = sub.id)
             SELECT EXISTS(SELECT 1 FROM sub WHERE id = ?2)",
            params![ancestor, candidate],
            |r| r.get(0),
        )?)
    }

    /// Move a task (and its subtasks) to another project, renumbering them.
    fn move_to_project(&self, id: i64, project_id: i64) -> Result<()> {
        let ids: Vec<i64> = {
            let mut stmt = self.conn.prepare(
                "WITH RECURSIVE sub(id) AS (
                    SELECT ?1 UNION SELECT t.id FROM tasks t JOIN sub ON t.parent_id = sub.id)
                 SELECT id FROM sub",
            )?;
            let rows = stmt.query_map([id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let statuses = self.list_statuses(Some(project_id))?;
        for tid in ids {
            let task = self.task_by_id(tid)?;
            let number: i64 = self.conn.query_row(
                "UPDATE projects SET next_number = next_number + 1 WHERE id = ?1 RETURNING next_number - 1",
                [project_id],
                |r| r.get(0),
            )?;
            let status_id = if statuses.iter().any(|s| s.id == task.status_id) {
                task.status_id
            } else {
                self.default_status(project_id, task.category)?.id
            };
            // Field values are project-scoped; drop the ones that don't exist in the target.
            self.conn.execute(
                "DELETE FROM field_values WHERE task_id = ?1 AND field_id IN
                   (SELECT id FROM field_defs WHERE project_id IS NOT NULL AND project_id != ?2)",
                params![tid, project_id],
            )?;
            self.conn.execute(
                "UPDATE tasks SET project_id = ?1, number = ?2, status_id = ?3 WHERE id = ?4",
                params![project_id, number, status_id, tid],
            )?;
        }
        Ok(())
    }

    fn set_tags(&self, task_id: i64, tags: &[String]) -> Result<()> {
        self.conn
            .execute("DELETE FROM task_tags WHERE task_id = ?1", [task_id])?;
        for tag in tags.iter().filter_map(|t| normalize_tag(t)) {
            self.conn
                .execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", [&tag])?;
            self.conn.execute(
                "INSERT OR IGNORE INTO task_tags (task_id, tag_id)
                 SELECT ?1, id FROM tags WHERE name = ?2 COLLATE NOCASE",
                params![task_id, tag],
            )?;
        }
        Ok(())
    }

    fn set_fields(
        &self,
        task_id: i64,
        project_id: i64,
        fields: &BTreeMap<String, Value>,
    ) -> Result<()> {
        if fields.is_empty() {
            return Ok(());
        }
        let defs = self.list_field_defs(Some(project_id))?;
        for (name, value) in fields {
            let def = defs
                .iter()
                .find(|d| d.name.eq_ignore_ascii_case(name.trim()))
                .ok_or_else(|| {
                    Error::not_found(format!(
                        "custom field '{name}' (available: {})",
                        defs.iter()
                            .map(|d| d.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                })?;
            if value.is_null() {
                self.conn.execute(
                    "DELETE FROM field_values WHERE task_id = ?1 AND field_id = ?2",
                    params![task_id, def.id],
                )?;
                continue;
            }
            let value = coerce_field(def.kind, &def.options, &def.name, value)?;
            self.conn.execute(
                "INSERT INTO field_values (task_id, field_id, value) VALUES (?1, ?2, ?3)
                 ON CONFLICT(task_id, field_id) DO UPDATE SET value = excluded.value",
                params![task_id, def.id, value.to_string()],
            )?;
        }
        Ok(())
    }

    // ---- lifecycle ------------------------------------------------------------------------

    pub fn complete_task(&self, actor: &Actor, reference: &str) -> Result<CompleteResult> {
        let id = self.resolve_task(reference)?;
        let before = self.task_by_id(id)?;
        self.authorize(actor, Capability::Update, Some(before.project_id))?;
        if before.category == StatusCategory::Done {
            return Ok(CompleteResult {
                task: before,
                next: None,
                review_requested: false,
            });
        }
        if !before.category.is_closed() && self.needs_review(actor)? {
            if let Some(review) = self.review_status(before.project_id)? {
                return self.request_review(actor, &before, &review);
            }
        }
        in_tx(&self.conn, || {
            let done = self.default_status(before.project_id, StatusCategory::Done)?;
            self.set_status(id, &done)?;
            self.conn.execute(
                "UPDATE tasks SET updated_at = ?1, updated_by = ?2 WHERE id = ?3",
                params![ts(Utc::now()), actor.to_string(), id],
            )?;
            let next = self.spawn_next_occurrence(actor, &self.task_by_id(id)?)?;
            self.emit_unblocked(actor, id)?;
            let task = self.task_by_id(id)?;
            self.emit(
                actor,
                "task.completed",
                "task",
                Some(id),
                format!("Completed {} \"{}\"", task.reference, task.title),
                json!({ "status": [before.status, task.status], "next": next.as_ref().map(|n| &n.reference) }),
            )?;
            Ok(CompleteResult {
                task,
                next,
                review_requested: false,
            })
        })
    }

    pub fn reopen_task(&self, actor: &Actor, reference: &str) -> Result<Task> {
        let id = self.resolve_task(reference)?;
        let before = self.task_by_id(id)?;
        self.authorize(actor, Capability::Update, Some(before.project_id))?;
        if !before.category.is_closed() {
            return Ok(before);
        }
        in_tx(&self.conn, || {
            let todo = self.default_status(before.project_id, StatusCategory::Todo)?;
            self.set_status(id, &todo)?;
            self.conn.execute(
                "UPDATE tasks SET updated_at = ?1, updated_by = ?2, completed_at = NULL WHERE id = ?3",
                params![ts(Utc::now()), actor.to_string(), id],
            )?;
            let task = self.task_by_id(id)?;
            self.emit(
                actor,
                "task.reopened",
                "task",
                Some(id),
                format!("Reopened {}", task.reference),
                json!({ "status": [before.status, task.status] }),
            )?;
            Ok(task)
        })
    }

    pub fn delete_task(&self, actor: &Actor, reference: &str) -> Result<Task> {
        let id = self.resolve_task(reference)?;
        let task = self.task_by_id(id)?;
        self.authorize(actor, Capability::Delete, Some(task.project_id))?;
        in_tx(&self.conn, || {
            self.conn.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
            self.emit(
                actor,
                "task.deleted",
                "task",
                Some(id),
                format!("Deleted {} \"{}\"", task.reference, task.title),
                json!({ "ref": task.reference, "title": task.title }),
            )?;
            Ok(task)
        })
    }

    /// Create the next instance of a recurring task that was just completed.
    fn spawn_next_occurrence(&self, actor: &Actor, task: &Task) -> Result<Option<Task>> {
        let Some(rule) = task.recurrence.as_deref() else {
            return Ok(None);
        };
        let now = Utc::now();
        let Some(next_due) = recurrence::next_due(rule, task.due_at, task.due_all_day, now)? else {
            return Ok(None);
        };
        let shift = next_due - task.due_at.unwrap_or(now);
        let todo = self.default_status(task.project_id, StatusCategory::Todo)?;
        let number: i64 = self.conn.query_row(
            "UPDATE projects SET next_number = next_number + 1 WHERE id = ?1 RETURNING next_number - 1",
            [task.project_id],
            |r| r.get(0),
        )?;
        let nowts = ts(now);
        self.conn.execute(
            "INSERT INTO tasks (project_id, number, title, description, status_id, priority, parent_id,
                due_at, due_all_day, scheduled_start, scheduled_end, estimate_min, assignee, recurrence,
                links, position, created_by, updated_by, created_at, updated_at)
             SELECT project_id, ?1, title, description, ?2, priority, parent_id, ?3, due_all_day,
                ?4, ?5, estimate_min, assignee, recurrence, links, position, ?6, ?6, ?7, ?7
             FROM tasks WHERE id = ?8",
            params![
                number,
                todo.id,
                ts(next_due),
                task.scheduled_start.map(|s| ts(s + shift)),
                task.scheduled_end.map(|s| ts(s + shift)),
                actor.to_string(),
                nowts,
                task.id
            ],
        )?;
        let new_id = self.conn.last_insert_rowid();
        self.conn.execute(
            "INSERT INTO task_tags (task_id, tag_id) SELECT ?1, tag_id FROM task_tags WHERE task_id = ?2",
            params![new_id, task.id],
        )?;
        self.conn.execute(
            "INSERT INTO field_values (task_id, field_id, value) SELECT ?1, field_id, value FROM field_values WHERE task_id = ?2",
            params![new_id, task.id],
        )?;
        for r in self.reminders_for(task.id)? {
            self.conn.execute(
                "INSERT INTO reminders (task_id, remind_at) VALUES (?1, ?2)",
                params![new_id, ts(r.remind_at + shift)],
            )?;
        }
        // The rule lives on in the new instance only.
        self.conn.execute(
            "UPDATE tasks SET recurrence = NULL WHERE id = ?1",
            [task.id],
        )?;
        let next = self.task_by_id(new_id)?;
        self.emit(
            actor,
            "task.created",
            "task",
            Some(new_id),
            format!(
                "Created {} (next occurrence of {})",
                next.reference, task.reference
            ),
            json!({ "ref": next.reference, "recurrence_of": task.reference }),
        )?;
        Ok(Some(next))
    }

    // ---- comments & reminders -------------------------------------------------------------

    pub fn add_comment(&self, actor: &Actor, reference: &str, body: &str) -> Result<Comment> {
        let id = self.resolve_task(reference)?;
        let task = self.task_by_id(id)?;
        self.authorize(actor, Capability::Comment, Some(task.project_id))?;
        let body = body.trim();
        if body.is_empty() {
            return Err(Error::validation("comment cannot be empty"));
        }
        in_tx(&self.conn, || {
            let now = Utc::now();
            self.conn.execute(
                "INSERT INTO comments (task_id, author, body, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, actor.to_string(), body, ts(now)],
            )?;
            let cid = self.conn.last_insert_rowid();
            let preview: String = body.chars().take(80).collect();
            self.emit(
                actor,
                "comment.added",
                "task",
                Some(id),
                format!("Commented on {}: {preview}", task.reference),
                json!({ "comment_id": cid }),
            )?;
            Ok(Comment {
                id: cid,
                task_id: id,
                author: actor.to_string(),
                body: body.to_string(),
                created_at: db::parse_ts(&ts(now)),
            })
        })
    }

    fn reminders_for(&self, task_id: i64) -> Result<Vec<Reminder>> {
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM reminders WHERE task_id = ?1 ORDER BY remind_at")?;
        let rows = stmt.query_map([task_id], reminder_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_reminder(&self, actor: &Actor, reference: &str, when: &str) -> Result<Reminder> {
        let id = self.resolve_task(reference)?;
        let task = self.task_by_id(id)?;
        self.authorize(actor, Capability::Schedule, Some(task.project_id))?;
        let at = dates::parse(when)?.at;
        in_tx(&self.conn, || {
            self.conn.execute(
                "INSERT INTO reminders (task_id, remind_at) VALUES (?1, ?2)",
                params![id, ts(at)],
            )?;
            let rid = self.conn.last_insert_rowid();
            self.emit(
                actor,
                "reminder.added",
                "task",
                Some(id),
                format!(
                    "Reminder for {} at {}",
                    task.reference,
                    at.with_timezone(&Local).format("%Y-%m-%d %H:%M")
                ),
                json!({ "reminder_id": rid, "remind_at": ts(at) }),
            )?;
            Ok(Reminder {
                id: rid,
                task_id: id,
                remind_at: at,
                fired_at: None,
            })
        })
    }

    pub fn delete_reminder(&self, actor: &Actor, reminder_id: i64) -> Result<()> {
        let task_id: i64 = self
            .conn
            .query_row(
                "SELECT task_id FROM reminders WHERE id = ?1",
                [reminder_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("reminder #{reminder_id}")))?;
        let task = self.task_by_id(task_id)?;
        self.authorize(actor, Capability::Schedule, Some(task.project_id))?;
        in_tx(&self.conn, || {
            self.conn
                .execute("DELETE FROM reminders WHERE id = ?1", [reminder_id])?;
            self.emit(
                actor,
                "reminder.deleted",
                "task",
                Some(task_id),
                format!("Removed reminder from {}", task.reference),
                json!({ "reminder_id": reminder_id }),
            )?;
            Ok(())
        })
    }

    /// Pending reminders that are due at `now` (for the desktop notifier).
    pub fn due_reminders(&self, now: DateTime<Utc>) -> Result<Vec<DueReminder>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.* FROM reminders r JOIN tasks t ON t.id = r.task_id JOIN statuses s ON s.id = t.status_id
             WHERE r.fired_at IS NULL AND r.remind_at <= ?1 AND s.category IN ('todo', 'in_progress')
             ORDER BY r.remind_at",
        )?;
        let reminders = stmt
            .query_map([ts(now)], reminder_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        reminders
            .into_iter()
            .map(|reminder| {
                Ok(DueReminder {
                    task: self.task_by_id(reminder.task_id)?,
                    reminder,
                })
            })
            .collect()
    }

    pub fn mark_reminder_fired(&self, reminder_id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE reminders SET fired_at = ?1 WHERE id = ?2",
            params![ts(Utc::now()), reminder_id],
        )?;
        Ok(())
    }

    // ---- agent work queue -----------------------------------------------------------------

    pub fn claim_task(&self, actor: &Actor, reference: &str) -> Result<Task> {
        let id = self.resolve_task(reference)?;
        let task = self.task_by_id(id)?;
        self.authorize(actor, Capability::Claim, Some(task.project_id))?;
        let me = actor.to_string();
        if let Some(owner) = task.claimed_by.as_deref().filter(|o| *o != me) {
            return Err(Error::Conflict(format!(
                "{} is already claimed by {owner}",
                task.reference
            )));
        }
        if task.category.is_closed() {
            return Err(Error::Conflict(format!(
                "{} is already {}",
                task.reference, task.status
            )));
        }
        if task.blocked {
            return Err(Error::Conflict(format!(
                "{} is blocked by {} — finish those first",
                task.reference,
                task.blocked_by.join(", ")
            )));
        }
        if task.claimed_by.as_deref() == Some(me.as_str()) {
            return Ok(task);
        }
        in_tx(&self.conn, || {
            let now = ts(Utc::now());
            self.conn.execute(
                "UPDATE tasks SET claimed_by = ?1, claimed_at = ?2, updated_at = ?2, updated_by = ?1 WHERE id = ?3",
                params![me, now, id],
            )?;
            if task.category == StatusCategory::Todo {
                let doing = self.default_status(task.project_id, StatusCategory::InProgress)?;
                self.set_status(id, &doing)?;
            }
            let after = self.task_by_id(id)?;
            self.emit(
                actor,
                "task.claimed",
                "task",
                Some(id),
                format!("Claimed {}", after.reference),
                json!({ "status": [task.status, after.status] }),
            )?;
            Ok(after)
        })
    }

    /// Release a claim. The task goes back to `todo` unless `keep_status` is set.
    pub fn release_task(&self, actor: &Actor, reference: &str, keep_status: bool) -> Result<Task> {
        let id = self.resolve_task(reference)?;
        let task = self.task_by_id(id)?;
        self.authorize(actor, Capability::Claim, Some(task.project_id))?;
        let me = actor.to_string();
        match task.claimed_by.as_deref() {
            None => return Ok(task),
            Some(owner) if owner != me && actor.is_agent() => {
                return Err(Error::Conflict(format!(
                    "{} is claimed by {owner}, not you",
                    task.reference
                )))
            }
            _ => {}
        }
        in_tx(&self.conn, || {
            self.conn.execute(
                "UPDATE tasks SET claimed_by = NULL, claimed_at = NULL, updated_at = ?1, updated_by = ?2 WHERE id = ?3",
                params![ts(Utc::now()), me, id],
            )?;
            if !keep_status && task.category == StatusCategory::InProgress {
                let todo = self.default_status(task.project_id, StatusCategory::Todo)?;
                self.set_status(id, &todo)?;
            }
            let after = self.task_by_id(id)?;
            self.emit(
                actor,
                "task.released",
                "task",
                Some(id),
                format!("Released {}", after.reference),
                json!({}),
            )?;
            Ok(after)
        })
    }

    /// Tasks waiting for agents: open, unclaimed, assigned to this agent or any agent
    /// (and optionally unassigned ones), best first.
    pub fn agent_queue(
        &self,
        actor: &Actor,
        filter: &TaskFilter,
        include_unassigned: bool,
    ) -> Result<Vec<Task>> {
        let mut f = filter.clone();
        f.category = vec![StatusCategory::Todo];
        f.claimed_by = Some("none".into());
        f.assignee = None;
        f.blocked = Some(false);
        f.sort = SortKey::Priority;
        let limit = f.limit.take();
        let me = actor.to_string();
        let mut tasks: Vec<Task> = self
            .list_tasks(actor, &f)?
            .into_iter()
            .filter(|t| match t.assignee.as_deref() {
                Some("agent:*") => true,
                Some(a) if actor.is_agent() => a == me,
                Some(a) => a.starts_with("agent:"),
                None => include_unassigned,
            })
            .collect();
        // Explicitly assigned tasks first, then priority/due order (already sorted).
        tasks.sort_by_key(|t| t.assignee.as_deref() != Some(me.as_str()));
        if let Some(l) = limit.filter(|l| *l > 0) {
            tasks.truncate(l as usize);
        }
        Ok(tasks)
    }

    /// Claim the best available task from the agent queue.
    pub fn claim_next(
        &self,
        actor: &Actor,
        filter: &TaskFilter,
        include_unassigned: bool,
    ) -> Result<Option<Task>> {
        if !actor.is_agent() {
            return Err(Error::validation(
                "claiming from the queue requires an agent identity (set TUDOLI_AGENT or --agent)",
            ));
        }
        for task in self.agent_queue(actor, filter, include_unassigned)? {
            match self.claim_task(actor, &task.reference) {
                Ok(t) => return Ok(Some(t)),
                Err(Error::Conflict(_)) => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    // ---- planning views -------------------------------------------------------------------

    /// Open tasks due or scheduled within `days` days from `from` (local dates), grouped by day.
    /// Overdue tasks are collected into a leading `overdue` group.
    pub fn agenda(
        &self,
        actor: &Actor,
        from: Option<NaiveDate>,
        days: i64,
        project: Option<&str>,
    ) -> Result<Vec<AgendaDay>> {
        let today = Local::now().date_naive();
        let from = from.unwrap_or(today);
        let days = days.clamp(1, 366);
        let end = local_day_start(from + Duration::days(days));
        let start = local_day_start(from);
        let filter = TaskFilter {
            project: project.map(str::to_string),
            sort: SortKey::Due,
            ..Default::default()
        };
        let tasks = self.list_tasks(actor, &filter)?;
        let mut overdue = Vec::new();
        let mut by_day: BTreeMap<NaiveDate, Vec<Task>> = BTreeMap::new();
        for task in tasks {
            let when = task
                .scheduled_start
                .filter(|s| *s >= start && *s < end)
                .or(task.due_at);
            let Some(when) = when else { continue };
            if when < start {
                if from == today {
                    overdue.push(task);
                }
                continue;
            }
            if when >= end {
                continue;
            }
            by_day
                .entry(when.with_timezone(&Local).date_naive())
                .or_default()
                .push(task);
        }
        let mut out = Vec::new();
        if !overdue.is_empty() {
            out.push(AgendaDay {
                date: today,
                overdue: true,
                tasks: overdue,
            });
        }
        out.extend(by_day.into_iter().map(|(date, mut tasks)| {
            tasks.sort_by_key(|t| {
                (
                    t.scheduled_start.or(t.due_at),
                    std::cmp::Reverse(t.priority),
                )
            });
            AgendaDay {
                date,
                overdue: false,
                tasks,
            }
        }));
        Ok(out)
    }

    /// Compact snapshot for agents: what's in flight, overdue, next up and queued.
    pub fn context(&self, actor: &Actor, project: Option<&str>) -> Result<ProjectContext> {
        let project = project.map(|p| self.get_project(actor, p)).transpose()?;
        let key = project.as_ref().map(|p| p.key.clone());
        let base = TaskFilter {
            project: key.clone(),
            ..Default::default()
        };
        let all = self.list_tasks(
            actor,
            &TaskFilter {
                include_closed: true,
                ..base.clone()
            },
        )?;
        let mut counts = BTreeMap::new();
        for t in &all {
            *counts.entry(t.category.as_str().to_string()).or_insert(0) += 1;
        }
        let now = Utc::now();
        let open: Vec<Task> = all
            .into_iter()
            .filter(|t| !t.category.is_closed())
            .collect();
        let in_progress = open
            .iter()
            .filter(|t| t.category == StatusCategory::InProgress)
            .cloned()
            .collect();
        let overdue = open
            .iter()
            .filter(|t| {
                t.due_at.is_some_and(|d| {
                    if t.due_all_day {
                        d + Duration::days(1) <= now
                    } else {
                        d < now
                    }
                })
            })
            .cloned()
            .collect();
        let mut next_up: Vec<Task> = open
            .iter()
            .filter(|t| t.category == StatusCategory::Todo && !t.blocked)
            .cloned()
            .collect();
        next_up.sort_by_key(|t| {
            (
                std::cmp::Reverse(t.priority),
                t.due_at.is_none(),
                t.due_at,
                t.position as i64,
            )
        });
        next_up.truncate(10);
        let agent_queue = self.agent_queue(
            actor,
            &TaskFilter {
                limit: Some(10),
                ..base
            },
            false,
        )?;
        let recent_activity = self.list_events(
            actor,
            &crate::models::EventFilter {
                limit: Some(10),
                ..Default::default()
            },
        )?;
        Ok(ProjectContext {
            project,
            counts,
            in_progress,
            overdue,
            next_up,
            agent_queue,
            recent_activity,
        })
    }
}

fn reminder_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: r.get("id")?,
        task_id: r.get("task_id")?,
        remind_at: db::parse_ts(&r.get::<_, String>("remind_at")?),
        fired_at: db::parse_ts_opt(r.get("fired_at")?),
    })
}

fn validate_schedule(start: Option<DateTime<Utc>>, end: Option<DateTime<Utc>>) -> Result<()> {
    match (start, end) {
        (None, Some(_)) => Err(Error::validation(
            "scheduled end requires a scheduled start",
        )),
        (Some(s), Some(e)) if e <= s => Err(Error::validation("scheduled end must be after start")),
        _ => Ok(()),
    }
}

fn clean_links(links: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in links.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if !out.iter().any(|x| x == l) {
            out.push(l.to_string());
        }
    }
    out
}

fn coerce_field(kind: FieldKind, options: &[String], name: &str, value: &Value) -> Result<Value> {
    let bad = || {
        Error::validation(format!(
            "invalid value {value} for {} field '{name}'",
            kind.as_str()
        ))
    };
    Ok(match kind {
        FieldKind::Text | FieldKind::Url => match value {
            Value::String(s) => Value::String(s.trim().to_string()),
            other => Value::String(other.to_string()),
        },
        FieldKind::Number => match value {
            Value::Number(_) => value.clone(),
            Value::String(s) => s
                .trim()
                .parse::<f64>()
                .map(|n| json!(n))
                .map_err(|_| bad())?,
            _ => return Err(bad()),
        },
        FieldKind::Bool => match value {
            Value::Bool(_) => value.clone(),
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" | "1" | "y" => Value::Bool(true),
                "false" | "no" | "0" | "n" => Value::Bool(false),
                _ => return Err(bad()),
            },
            _ => return Err(bad()),
        },
        FieldKind::Select => {
            let s = value.as_str().ok_or_else(bad)?.trim();
            let opt = options
                .iter()
                .find(|o| o.eq_ignore_ascii_case(s))
                .ok_or_else(|| {
                    Error::validation(format!(
                        "'{s}' is not an option of '{name}' ({})",
                        options.join(", ")
                    ))
                })?;
            Value::String(opt.clone())
        }
        FieldKind::Date => {
            let s = value.as_str().ok_or_else(bad)?;
            let d = dates::parse(s)?;
            Value::String(d.at.with_timezone(&Local).date_naive().to_string())
        }
    })
}

/// Field-level diff between two task snapshots: `{field: [before, after]}`.
fn diff(before: &Task, after: &Task) -> Map<String, Value> {
    const IGNORED: [&str; 7] = [
        "updated_at",
        "updated_by",
        "subtasks_total",
        "subtasks_done",
        "status_id",
        "category",
        "project_id",
    ];
    let (Ok(Value::Object(b)), Ok(Value::Object(a))) =
        (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return Map::new();
    };
    let mut out = Map::new();
    for (k, av) in &a {
        if IGNORED.contains(&k.as_str()) {
            continue;
        }
        let bv = b.get(k).cloned().unwrap_or(Value::Null);
        if &bv != av {
            out.insert(k.clone(), json!([bv, av]));
        }
    }
    out
}
