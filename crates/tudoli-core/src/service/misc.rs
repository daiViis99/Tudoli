use std::collections::BTreeMap;

use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde_json::{json, Value};

use super::{in_tx, Tudoli};
use crate::db::{self, ts};
use crate::error::{Error, Result};
use crate::models::{
    Actor, Capability, Event, EventFilter, FieldDef, FieldKind, NewFieldDef, SavedView, Tag,
    TaskFilter, ViewInput, ViewLayout,
};
use crate::{dates, quickadd};

impl Tudoli {
    // ---- tags -----------------------------------------------------------------------------

    pub fn list_tags(&self, actor: &Actor) -> Result<Vec<Tag>> {
        self.authorize(actor, Capability::Read, None)?;
        let mut stmt = self.conn.prepare(
            "SELECT g.id, g.name, g.color,
               (SELECT COUNT(*) FROM task_tags tt JOIN tasks t ON t.id = tt.task_id
                  JOIN statuses s ON s.id = t.status_id
                WHERE tt.tag_id = g.id AND s.category IN ('todo', 'in_progress')) AS open_tasks
             FROM tags g
             WHERE EXISTS (SELECT 1 FROM task_tags tt WHERE tt.tag_id = g.id) OR g.color IS NOT NULL
             ORDER BY g.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Tag {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                open_tasks: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn update_tag(
        &self,
        actor: &Actor,
        name: &str,
        new_name: Option<&str>,
        color: Option<Option<String>>,
    ) -> Result<()> {
        self.authorize(actor, Capability::Update, None)?;
        let id: i64 = self
            .conn
            .query_row(
                "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
                [name.trim_start_matches('#')],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("tag '{name}'")))?;
        in_tx(&self.conn, || {
            if let Some(n) = new_name
                .map(|n| n.trim().trim_start_matches('#'))
                .filter(|n| !n.is_empty())
            {
                self.conn
                    .execute("UPDATE tags SET name = ?1 WHERE id = ?2", params![n, id])?;
            }
            if let Some(c) = color {
                self.conn
                    .execute("UPDATE tags SET color = ?1 WHERE id = ?2", params![c, id])?;
            }
            self.emit(
                actor,
                "tag.updated",
                "tag",
                Some(id),
                format!("Updated tag {name}"),
                json!({}),
            )?;
            Ok(())
        })
    }

    pub fn delete_tag(&self, actor: &Actor, name: &str) -> Result<()> {
        self.authorize(actor, Capability::Delete, None)?;
        in_tx(&self.conn, || {
            let n = self.conn.execute(
                "DELETE FROM tags WHERE name = ?1 COLLATE NOCASE",
                [name.trim_start_matches('#')],
            )?;
            if n == 0 {
                return Err(Error::not_found(format!("tag '{name}'")));
            }
            self.emit(
                actor,
                "tag.deleted",
                "tag",
                None,
                format!("Deleted tag {name}"),
                json!({}),
            )?;
            Ok(())
        })
    }

    // ---- custom fields --------------------------------------------------------------------

    /// Field definitions visible in a project (global + project-specific).
    pub fn list_field_defs(&self, project_id: Option<i64>) -> Result<Vec<FieldDef>> {
        let mut stmt = self.conn.prepare(
            "SELECT * FROM field_defs WHERE project_id IS NULL OR project_id = ?1 ORDER BY position, id",
        )?;
        let rows = stmt.query_map([project_id], |r| {
            let kind: String = r.get("kind")?;
            let options: String = r.get("options")?;
            Ok(FieldDef {
                id: r.get("id")?,
                project_id: r.get("project_id")?,
                name: r.get("name")?,
                kind: kind.parse().unwrap_or(FieldKind::Text),
                options: serde_json::from_str(&options).unwrap_or_default(),
                position: r.get("position")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_field_def(&self, actor: &Actor, input: NewFieldDef) -> Result<FieldDef> {
        self.authorize(actor, Capability::Update, input.project_id)?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::validation("field name is required"));
        }
        if self
            .list_field_defs(input.project_id)?
            .iter()
            .any(|d| d.name.eq_ignore_ascii_case(&name))
        {
            return Err(Error::Conflict(format!("field '{name}' already exists")));
        }
        if input.kind == FieldKind::Select && input.options.is_empty() {
            return Err(Error::validation("select fields need at least one option"));
        }
        in_tx(&self.conn, || {
            let position: f64 = self.conn.query_row(
                "SELECT COALESCE(MAX(position), 0) + 1 FROM field_defs",
                [],
                |r| r.get(0),
            )?;
            self.conn.execute(
                "INSERT INTO field_defs (project_id, name, kind, options, position) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    input.project_id,
                    name,
                    input.kind.as_str(),
                    serde_json::to_string(&input.options)?,
                    position
                ],
            )?;
            let id = self.conn.last_insert_rowid();
            self.emit(
                actor,
                "field.created",
                "field",
                Some(id),
                format!("Created field {name}"),
                json!({}),
            )?;
            Ok(self
                .list_field_defs(input.project_id)?
                .into_iter()
                .find(|d| d.id == id)
                .expect("just inserted"))
        })
    }

    pub fn delete_field_def(&self, actor: &Actor, id: i64) -> Result<()> {
        let project_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT project_id FROM field_defs WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("field #{id}")))?;
        self.authorize(actor, Capability::Delete, project_id)?;
        in_tx(&self.conn, || {
            self.conn
                .execute("DELETE FROM field_defs WHERE id = ?1", [id])?;
            self.emit(
                actor,
                "field.deleted",
                "field",
                Some(id),
                "Deleted custom field",
                json!({}),
            )?;
            Ok(())
        })
    }

    // ---- saved views ----------------------------------------------------------------------

    pub fn list_views(&self, actor: &Actor) -> Result<Vec<SavedView>> {
        self.authorize(actor, Capability::Read, None)?;
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM views ORDER BY position, id")?;
        let rows = stmt.query_map([], |r| {
            let layout: String = r.get("layout")?;
            let filter: String = r.get("filter")?;
            Ok(SavedView {
                id: r.get("id")?,
                name: r.get("name")?,
                icon: r.get("icon")?,
                layout: serde_json::from_value(Value::String(layout)).unwrap_or(ViewLayout::List),
                filter: serde_json::from_str::<TaskFilter>(&filter).unwrap_or_default(),
                group_by: r.get("group_by")?,
                position: r.get("position")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Create (no `id`) or replace (with `id`) a saved view.
    pub fn save_view(&self, actor: &Actor, input: ViewInput) -> Result<SavedView> {
        self.authorize(actor, Capability::Update, None)?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::validation("view name is required"));
        }
        let layout = serde_json::to_value(input.layout)?;
        let filter = serde_json::to_string(&input.filter)?;
        let id = in_tx(&self.conn, || {
            let id = match input.id {
                Some(id) => {
                    let n = self.conn.execute(
                        "UPDATE views SET name = ?1, icon = ?2, layout = ?3, filter = ?4, group_by = ?5,
                           position = COALESCE(?6, position) WHERE id = ?7",
                        params![name, input.icon, layout.as_str(), filter, input.group_by, input.position, id],
                    )?;
                    if n == 0 {
                        return Err(Error::not_found(format!("view #{id}")));
                    }
                    id
                }
                None => {
                    let position: f64 = match input.position {
                        Some(p) => p,
                        None => self.conn.query_row(
                            "SELECT COALESCE(MAX(position), 0) + 1 FROM views",
                            [],
                            |r| r.get(0),
                        )?,
                    };
                    self.conn.execute(
                        "INSERT INTO views (name, icon, layout, filter, group_by, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![name, input.icon, layout.as_str(), filter, input.group_by, position],
                    )?;
                    self.conn.last_insert_rowid()
                }
            };
            self.emit(
                actor,
                "view.saved",
                "view",
                Some(id),
                format!("Saved view {name}"),
                json!({}),
            )?;
            Ok(id)
        })?;
        self.list_views(actor)?
            .into_iter()
            .find(|v| v.id == id)
            .ok_or_else(|| Error::not_found(format!("view #{id}")))
    }

    pub fn delete_view(&self, actor: &Actor, id: i64) -> Result<()> {
        self.authorize(actor, Capability::Update, None)?;
        in_tx(&self.conn, || {
            if self.conn.execute("DELETE FROM views WHERE id = ?1", [id])? == 0 {
                return Err(Error::not_found(format!("view #{id}")));
            }
            self.emit(
                actor,
                "view.deleted",
                "view",
                Some(id),
                "Deleted view",
                json!({}),
            )?;
            Ok(())
        })
    }

    // ---- settings -------------------------------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Result<Option<Value>> {
        Ok(db::get_setting_raw(&self.conn, key)?.and_then(|v| serde_json::from_str(&v).ok()))
    }

    pub fn all_settings(&self) -> Result<BTreeMap<String, Value>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM settings ORDER BY key")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (k, v) = row?;
            out.insert(k, serde_json::from_str(&v).unwrap_or(Value::Null));
        }
        Ok(out)
    }

    /// Set (or with `null`, remove) a setting. Agents cannot change settings.
    pub fn set_setting(&self, actor: &Actor, key: &str, value: Value) -> Result<()> {
        if actor.is_agent() {
            return Err(Error::PermissionDenied {
                agent: actor.to_string(),
                action: format!("change setting '{key}'"),
            });
        }
        let key = key.trim();
        if key.is_empty() {
            return Err(Error::validation("setting key is required"));
        }
        in_tx(&self.conn, || {
            if value.is_null() {
                self.conn
                    .execute("DELETE FROM settings WHERE key = ?1", [key])?;
            } else {
                self.conn.execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, value.to_string()],
                )?;
            }
            self.emit(
                actor,
                "setting.changed",
                "setting",
                None,
                format!("Changed setting {key}"),
                json!({ "key": key }),
            )?;
            Ok(())
        })
    }

    // ---- events (audit log / change feed) --------------------------------------------------

    pub fn list_events(&self, actor: &Actor, filter: &EventFilter) -> Result<Vec<Event>> {
        self.authorize(actor, Capability::Read, None)?;
        let mut clauses = vec!["1 = 1".to_string()];
        let mut args: Vec<SqlValue> = Vec::new();
        if let Some(after) = filter.after_seq {
            clauses.push("seq > ?".into());
            args.push(after.into());
        }
        if let Some(a) = filter.actor.as_deref().filter(|a| !a.is_empty()) {
            match a {
                "agents" | "agent:*" => clauses.push("actor LIKE 'agent:%'".into()),
                _ => {
                    clauses.push("actor = ?".into());
                    args.push(a.parse::<Actor>()?.to_string().into());
                }
            }
        }
        if let Some(e) = filter.entity.as_deref() {
            clauses.push("entity = ?".into());
            args.push(e.to_string().into());
        }
        if let Some(id) = filter.entity_id {
            clauses.push("entity_id = ?".into());
            args.push(id.into());
        }
        if let Some(since) = filter.since.as_deref().filter(|s| !s.is_empty()) {
            clauses.push("ts >= ?".into());
            args.push(ts(dates::parse(since)?.at).into());
        }
        let limit = filter.limit.unwrap_or(100).clamp(1, 1000);
        let sql = format!(
            "SELECT * FROM events WHERE {} ORDER BY seq DESC LIMIT {limit}",
            clauses.join(" AND ")
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), Tudoli::event_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Parse quick-add text without creating anything (for live previews).
    pub fn parse_quick_add(&self, text: &str) -> quickadd::QuickAdd {
        quickadd::parse(text)
    }

    /// Everything in the database as JSON (backup / export).
    pub fn export(&self) -> Result<Value> {
        let user = Actor::User;
        Ok(json!({
            "version": 1,
            "exported_at": ts(chrono::Utc::now()),
            "projects": self.list_projects(&user, true)?,
            "statuses": self.list_statuses(None)?,
            "fields": self.list_field_defs(None)?,
            "tasks": self.list_tasks(&user, &TaskFilter { include_closed: true, ..Default::default() })?,
            "views": self.list_views(&user)?,
            "settings": self.all_settings()?,
            "agents": self.list_agents()?,
        }))
    }
}
