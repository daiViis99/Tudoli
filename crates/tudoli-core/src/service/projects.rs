use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde_json::json;

use super::{clean_opt, in_tx, Tudoli};
use crate::db::{self, ts, INBOX_KEY};
use crate::error::{Error, Result};
use crate::models::{
    Actor, Capability, NewProject, NewStatus, Project, ProjectPatch, Status, StatusCategory,
    StatusPatch,
};
use crate::{FieldKind, NewFieldDef, NewTask};

const PROJECT_SELECT: &str = "
    SELECT p.*,
      (SELECT COUNT(*) FROM tasks t JOIN statuses s ON s.id = t.status_id
        WHERE t.project_id = p.id AND s.category IN ('todo', 'in_progress')) AS open_tasks
    FROM projects p";

fn project_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get("id")?,
        name: row.get("name")?,
        key: row.get("key")?,
        description: row.get("description")?,
        repo_path: row.get("repo_path")?,
        kind: row.get("kind")?,
        color: row.get("color")?,
        icon: row.get("icon")?,
        archived: row.get("archived")?,
        position: row.get("position")?,
        open_tasks: row.get("open_tasks")?,
        created_at: db::parse_ts(&row.get::<_, String>("created_at")?),
        updated_at: db::parse_ts(&row.get::<_, String>("updated_at")?),
    })
}

fn status_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Status> {
    let cat: String = row.get("category")?;
    Ok(Status {
        id: row.get("id")?,
        project_id: row.get("project_id")?,
        name: row.get("name")?,
        category: cat.parse().unwrap_or(StatusCategory::Todo),
        color: row.get("color")?,
        position: row.get("position")?,
    })
}

/// Derive a short uppercase key from a project name (`"Tudoli Desktop"` → `"TD"`, `"api"` → `"API"`).
pub fn derive_key(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let key: String = if words.len() >= 2 {
        words
            .iter()
            .filter_map(|w| w.chars().next())
            .take(4)
            .collect()
    } else {
        words
            .first()
            .map(|w| w.chars().take(4).collect())
            .unwrap_or_default()
    };
    let key = key.to_ascii_uppercase();
    if key.is_empty() || key.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("P{key}")
    } else {
        key
    }
}

fn validate_key(key: &str) -> Result<String> {
    let key = key.trim().to_ascii_uppercase();
    let ok = (1..=10).contains(&key.len())
        && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && key.chars().all(|c| c.is_ascii_alphanumeric());
    if ok {
        Ok(key)
    } else {
        Err(Error::validation(format!(
            "invalid project key '{key}' (1-10 letters/digits, starting with a letter)"
        )))
    }
}

pub fn canonical(path: &str) -> String {
    let p = PathBuf::from(path);
    normalize_path(&std::fs::canonicalize(&p).unwrap_or(p).to_string_lossy())
}

/// Stable string form of a path: no Windows `\\?\` prefix, `/` separators, no trailing slash.
fn normalize_path(path: &str) -> String {
    let p = path
        .strip_prefix(r"\\?\")
        .unwrap_or(path)
        .replace('\\', "/");
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Whether `target` is `repo` or inside it (case-insensitive on Windows).
fn path_within(target: &str, repo: &str) -> bool {
    let (t, r) = if cfg!(windows) {
        (target.to_lowercase(), repo.to_lowercase())
    } else {
        (target.to_string(), repo.to_string())
    };
    t == r || t.starts_with(&format!("{}/", r.trim_end_matches('/')))
}

impl Tudoli {
    pub fn list_projects(&self, actor: &Actor, include_archived: bool) -> Result<Vec<Project>> {
        self.authorize(actor, Capability::Read, None)?;
        let scope = self.scope_for(actor)?;
        let mut stmt = self.conn.prepare(&format!(
            "{PROJECT_SELECT} WHERE (?1 OR p.archived = 0) ORDER BY p.position, p.id"
        ))?;
        let rows = stmt.query_map([include_archived], project_from_row)?;
        let mut out = Vec::new();
        for p in rows {
            let p = p?;
            if scope
                .as_ref()
                .is_none_or(|s| s.iter().any(|k| k.eq_ignore_ascii_case(&p.key)))
            {
                out.push(p);
            }
        }
        Ok(out)
    }

    /// Find a project by id, key or name (case-insensitive).
    pub fn find_project(&self, ident: &str) -> Result<Project> {
        let ident = ident.trim();
        let by_id = ident.parse::<i64>().ok();
        self.conn
            .query_row(
                &format!(
                    "{PROJECT_SELECT} WHERE p.id = ?1 OR p.key = ?2 COLLATE NOCASE OR p.name = ?2 COLLATE NOCASE
                     ORDER BY (p.id = ?1) DESC, (p.key = ?2 COLLATE NOCASE) DESC LIMIT 1"
                ),
                params![by_id, ident],
                project_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("project '{ident}'")))
    }

    pub fn get_project(&self, actor: &Actor, ident: &str) -> Result<Project> {
        let p = self.find_project(ident)?;
        self.authorize(actor, Capability::Read, Some(p.id))?;
        Ok(p)
    }

    pub(crate) fn project_by_id(&self, id: i64) -> Result<Project> {
        self.conn
            .query_row(
                &format!("{PROJECT_SELECT} WHERE p.id = ?1"),
                [id],
                project_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("project #{id}")))
    }

    fn repo_root(&self, actor: &Actor, ident: &str) -> Result<(Project, PathBuf)> {
        let p = self.get_project(actor, ident)?;
        let root = p.repo_path.as_deref().map(PathBuf::from).ok_or_else(|| {
            Error::validation(format!(
                "project {} has no repository folder — link one in Settings → Projects",
                p.key
            ))
        })?;
        Ok((p, root))
    }

    /// File tree, key documents and recent history of the project's repository folder.
    pub fn repo_context(&self, actor: &Actor, ident: &str) -> Result<crate::repo::RepoContext> {
        let (_, root) = self.repo_root(actor, ident)?;
        crate::repo::scan(&root)
    }

    /// One text file from the project's repository folder (secrets and binaries are refused).
    pub fn read_repo_file(&self, actor: &Actor, ident: &str, path: &str) -> Result<String> {
        let (_, root) = self.repo_root(actor, ident)?;
        crate::repo::read_file(&root, path)
    }

    pub fn inbox(&self) -> Result<Project> {
        self.find_project(INBOX_KEY)
    }

    /// Project whose `repo_path` contains `path` (deepest match wins).
    pub fn project_for_path(&self, path: &Path) -> Result<Option<Project>> {
        let target = canonical(&path.to_string_lossy());
        let mut stmt = self.conn.prepare(&format!(
            "{PROJECT_SELECT} WHERE p.repo_path IS NOT NULL AND p.archived = 0"
        ))?;
        let projects = stmt
            .query_map([], project_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(projects
            .into_iter()
            .filter(|p| {
                let repo = p.repo_path.as_deref().unwrap_or_default();
                path_within(&target, repo)
            })
            .max_by_key(|p| p.repo_path.as_ref().map_or(0, |r| r.len())))
    }

    pub fn create_project(&self, actor: &Actor, input: NewProject) -> Result<Project> {
        self.authorize(actor, Capability::Create, None)?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::validation("project name is required"));
        }
        let key = match input
            .key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            Some(k) => {
                let k = validate_key(k)?;
                if self
                    .find_project(&k)
                    .is_ok_and(|p| p.key.eq_ignore_ascii_case(&k))
                {
                    return Err(Error::Conflict(format!("project key '{k}' already exists")));
                }
                k
            }
            None => self.unique_key(&derive_key(&name))?,
        };
        let template = match clean_opt(input.template.clone()) {
            Some(id) => Some(crate::templates::find(&id).ok_or_else(|| {
                Error::not_found(format!(
                    "project template '{id}' (see list_project_templates)"
                ))
            })?),
            None => None,
        };
        let repo_path = clean_opt(input.repo_path).map(|p| canonical(&p));
        if let Some(repo) = &repo_path {
            let taken: Option<String> = self
                .conn
                .query_row(
                    "SELECT key FROM projects WHERE repo_path = ?1",
                    [repo],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(k) = taken {
                return Err(Error::Conflict(format!(
                    "{repo} is already linked to project {k}"
                )));
            }
        }
        in_tx(&self.conn, || {
            let now = ts(Utc::now());
            let position: f64 = self.conn.query_row(
                "SELECT COALESCE(MAX(position), 0) + 1 FROM projects",
                [],
                |r| r.get(0),
            )?;
            self.conn.execute(
                "INSERT INTO projects (name, key, description, repo_path, kind, color, icon, position, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
                params![
                    name,
                    key,
                    clean_opt(input.description).or(template.map(|t| t.description.to_string())),
                    repo_path,
                    template.map_or("code", |t| t.id),
                    clean_opt(input.color).or(template.map(|t| t.color.to_string())),
                    clean_opt(input.icon).or(template.map(|t| t.icon.to_string())),
                    position,
                    now
                ],
            )?;
            let id = self.conn.last_insert_rowid();
            if let Some(tpl) = template {
                self.apply_template(actor, id, &key, tpl)?;
            }
            self.emit(
                actor,
                "project.created",
                "project",
                Some(id),
                format!("Created project {name} ({key})"),
                json!({ "key": key, "repo_path": repo_path }),
            )?;
            self.project_by_id(id)
        })
    }

    /// Add a template's statuses, fields and starter tasks to a freshly created project.
    fn apply_template(
        &self,
        actor: &Actor,
        project_id: i64,
        key: &str,
        tpl: &crate::templates::Template,
    ) -> Result<()> {
        for (name, category, color) in tpl.statuses {
            self.create_status(
                actor,
                NewStatus {
                    name: (*name).into(),
                    category: category.parse().unwrap_or(StatusCategory::Todo),
                    project_id: Some(project_id),
                    color: Some((*color).into()),
                },
            )?;
        }
        for (name, kind, options) in tpl.fields {
            self.create_field_def(
                actor,
                NewFieldDef {
                    name: (*name).into(),
                    kind: kind.parse().unwrap_or(FieldKind::Text),
                    project_id: Some(project_id),
                    options: options.iter().map(|o| (*o).to_string()).collect(),
                },
            )?;
        }
        for st in tpl.starters {
            self.create_task(
                actor,
                NewTask {
                    title: st.title.into(),
                    project: Some(key.into()),
                    due: st.due.map(str::to_string),
                    recurrence: st.recurrence.map(str::to_string),
                    ..Default::default()
                },
            )?;
        }
        Ok(())
    }

    fn unique_key(&self, base: &str) -> Result<String> {
        let base = validate_key(base).unwrap_or_else(|_| "PRJ".to_string());
        for n in 0..1000 {
            let candidate = if n == 0 {
                base.clone()
            } else {
                format!("{}{n}", &base[..base.len().min(8)])
            };
            let exists: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE key = ?1 COLLATE NOCASE)",
                [&candidate],
                |r| r.get(0),
            )?;
            if !exists {
                return Ok(candidate);
            }
        }
        Err(Error::Conflict(
            "could not derive a unique project key".into(),
        ))
    }

    pub fn update_project(
        &self,
        actor: &Actor,
        ident: &str,
        patch: ProjectPatch,
    ) -> Result<Project> {
        let before = self.find_project(ident)?;
        self.authorize(actor, Capability::Update, Some(before.id))?;
        in_tx(&self.conn, || {
            let id = before.id;
            let now = ts(Utc::now());
            if let Some(name) = patch.name.map(|n| n.trim().to_string()) {
                if name.is_empty() {
                    return Err(Error::validation("project name cannot be empty"));
                }
                self.conn.execute(
                    "UPDATE projects SET name = ?1 WHERE id = ?2",
                    params![name, id],
                )?;
            }
            if let Some(v) = patch.description {
                self.conn.execute(
                    "UPDATE projects SET description = ?1 WHERE id = ?2",
                    params![clean_opt(v), id],
                )?;
            }
            if let Some(v) = patch.repo_path {
                self.conn.execute(
                    "UPDATE projects SET repo_path = ?1 WHERE id = ?2",
                    params![clean_opt(v).map(|p| canonical(&p)), id],
                )?;
            }
            if let Some(v) = patch.color {
                self.conn.execute(
                    "UPDATE projects SET color = ?1 WHERE id = ?2",
                    params![clean_opt(v), id],
                )?;
            }
            if let Some(v) = patch.icon {
                self.conn.execute(
                    "UPDATE projects SET icon = ?1 WHERE id = ?2",
                    params![clean_opt(v), id],
                )?;
            }
            if let Some(v) = patch.archived {
                if v && before.key == INBOX_KEY {
                    return Err(Error::validation("the Inbox cannot be archived"));
                }
                self.conn.execute(
                    "UPDATE projects SET archived = ?1 WHERE id = ?2",
                    params![v, id],
                )?;
            }
            if let Some(v) = patch.position {
                self.conn.execute(
                    "UPDATE projects SET position = ?1 WHERE id = ?2",
                    params![v, id],
                )?;
            }
            self.conn.execute(
                "UPDATE projects SET updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            let after = self.project_by_id(id)?;
            self.emit(
                actor,
                "project.updated",
                "project",
                Some(id),
                format!("Updated project {}", after.name),
                json!({}),
            )?;
            Ok(after)
        })
    }

    /// Delete a project and all its tasks. The Inbox cannot be deleted.
    pub fn delete_project(&self, actor: &Actor, ident: &str) -> Result<()> {
        let p = self.find_project(ident)?;
        self.authorize(actor, Capability::Delete, Some(p.id))?;
        if p.key == INBOX_KEY {
            return Err(Error::validation("the Inbox cannot be deleted"));
        }
        in_tx(&self.conn, || {
            self.conn
                .execute("DELETE FROM projects WHERE id = ?1", [p.id])?;
            self.emit(
                actor,
                "project.deleted",
                "project",
                Some(p.id),
                format!("Deleted project {} ({})", p.name, p.key),
                json!({ "key": p.key }),
            )?;
            Ok(())
        })
    }

    // ---- statuses -------------------------------------------------------------------------

    /// Statuses available in a project (global + project-specific), ordered by position.
    pub fn list_statuses(&self, project_id: Option<i64>) -> Result<Vec<Status>> {
        let mut stmt = self.conn.prepare(
            "SELECT * FROM statuses WHERE project_id IS NULL OR project_id = ?1
             ORDER BY position, id",
        )?;
        let rows = stmt.query_map([project_id], status_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn status_by_id(&self, id: i64) -> Result<Status> {
        self.conn
            .query_row(
                "SELECT * FROM statuses WHERE id = ?1",
                [id],
                status_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("status #{id}")))
    }

    pub(crate) fn find_status(&self, project_id: i64, name: &str) -> Result<Status> {
        let statuses = self.list_statuses(Some(project_id))?;
        let wanted = name.trim();
        if let Some(s) = statuses
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(wanted))
        {
            return Ok(s.clone());
        }
        // Allow a category name (e.g. "done", "in_progress") as a shortcut.
        if let Ok(cat) = wanted.parse::<StatusCategory>() {
            if let Some(s) = statuses.iter().find(|s| s.category == cat) {
                return Ok(s.clone());
            }
        }
        Err(Error::not_found(format!(
            "status '{wanted}' (available: {})",
            statuses
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )))
    }

    pub(crate) fn default_status(&self, project_id: i64, cat: StatusCategory) -> Result<Status> {
        let statuses = self.list_statuses(Some(project_id))?;
        if cat == StatusCategory::Todo {
            if let Some(name) = self.get_setting("ui.default_status")? {
                if let Some(s) = name
                    .as_str()
                    .and_then(|n| statuses.iter().find(|s| s.name.eq_ignore_ascii_case(n)))
                {
                    if s.category == StatusCategory::Todo {
                        return Ok(s.clone());
                    }
                }
            }
        }
        statuses
            .into_iter()
            .find(|s| s.category == cat)
            .ok_or_else(|| Error::not_found(format!("no status in category {}", cat.as_str())))
    }

    pub fn create_status(&self, actor: &Actor, input: NewStatus) -> Result<Status> {
        self.authorize(actor, Capability::Update, input.project_id)?;
        let name = input.name.trim();
        if name.is_empty() {
            return Err(Error::validation("status name is required"));
        }
        in_tx(&self.conn, || {
            let position: f64 = self.conn.query_row(
                "SELECT COALESCE(MAX(position), 0) + 1 FROM statuses",
                [],
                |r| r.get(0),
            )?;
            self.conn.execute(
                "INSERT INTO statuses (project_id, name, category, color, position) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![input.project_id, name, input.category.as_str(), input.color, position],
            )?;
            let id = self.conn.last_insert_rowid();
            self.emit(
                actor,
                "status.created",
                "status",
                Some(id),
                format!("Created status {name}"),
                json!({}),
            )?;
            self.status_by_id(id)
        })
    }

    pub fn update_status(&self, actor: &Actor, id: i64, patch: StatusPatch) -> Result<Status> {
        let before = self.status_by_id(id)?;
        self.authorize(actor, Capability::Update, before.project_id)?;
        in_tx(&self.conn, || {
            if let Some(name) = patch
                .name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
            {
                self.conn.execute(
                    "UPDATE statuses SET name = ?1 WHERE id = ?2",
                    params![name, id],
                )?;
            }
            if let Some(cat) = patch.category {
                self.conn.execute(
                    "UPDATE statuses SET category = ?1 WHERE id = ?2",
                    params![cat.as_str(), id],
                )?;
            }
            if let Some(color) = patch.color {
                self.conn.execute(
                    "UPDATE statuses SET color = ?1 WHERE id = ?2",
                    params![color, id],
                )?;
            }
            if let Some(pos) = patch.position {
                self.conn.execute(
                    "UPDATE statuses SET position = ?1 WHERE id = ?2",
                    params![pos, id],
                )?;
            }
            self.emit(
                actor,
                "status.updated",
                "status",
                Some(id),
                format!("Updated status {}", before.name),
                json!({}),
            )?;
            self.status_by_id(id)
        })
    }

    /// Delete a status; its tasks move to `replacement` (or the first status of the same category).
    pub fn delete_status(&self, actor: &Actor, id: i64, replacement: Option<i64>) -> Result<()> {
        let status = self.status_by_id(id)?;
        self.authorize(actor, Capability::Delete, status.project_id)?;
        let others: Vec<Status> = self
            .list_statuses(status.project_id)?
            .into_iter()
            .filter(|s| s.id != id)
            .collect();
        if !others.iter().any(|s| s.category == status.category)
            && matches!(status.category, StatusCategory::Todo | StatusCategory::Done)
        {
            return Err(Error::validation(format!(
                "at least one '{}' status must remain",
                status.category.as_str()
            )));
        }
        let target = match replacement {
            Some(r) => others
                .iter()
                .find(|s| s.id == r)
                .ok_or_else(|| Error::not_found(format!("status #{r}")))?,
            None => others
                .iter()
                .find(|s| s.category == status.category)
                .or_else(|| others.first())
                .ok_or_else(|| Error::validation("cannot delete the last status"))?,
        };
        in_tx(&self.conn, || {
            self.conn.execute(
                "UPDATE tasks SET status_id = ?1 WHERE status_id = ?2",
                params![target.id, id],
            )?;
            self.conn
                .execute("DELETE FROM statuses WHERE id = ?1", [id])?;
            self.emit(
                actor,
                "status.deleted",
                "status",
                Some(id),
                format!("Deleted status {}", status.name),
                json!({ "moved_to": target.name }),
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_keys() {
        assert_eq!(derive_key("Tudoli Desktop"), "TD");
        assert_eq!(derive_key("api"), "API");
        assert_eq!(derive_key("tudoli"), "TUDO");
        assert_eq!(derive_key("my-cool-web-app-x"), "MCWA");
        assert_eq!(derive_key("42"), "P42");
        assert_eq!(derive_key(""), "P");
    }

    #[test]
    fn normalizes_paths() {
        assert_eq!(normalize_path(r"\\?\C:\Users\me\repo\"), "C:/Users/me/repo");
        assert_eq!(normalize_path("/home/me/repo/"), "/home/me/repo");
        assert_eq!(normalize_path("/"), "/");
        assert!(path_within("/a/b/c", "/a/b"));
        assert!(!path_within("/a/bc", "/a/b"));
    }
}
