//! Proofroom integration: game assets of a Tudoli task are reviewed in Proofroom
//! (a separate review tool). Agents store the Tudoli reference on the Proofroom task; the sync
//! (network side in `tudoli-proofroom`) fetches Proofroom's change feed and hands each page to
//! [`Tudoli::apply_proofroom_sync`], which mirrors it here:
//!
//! * version waiting for review → the task moves to **Review**
//! * version returned           → back to the agent queue (Todo, unclaimed) with the reviewer's comments
//! * approved / in the game     → **Done**
//! * agent's "done" report      → a task in the Inbox
//!
//! Every change is applied once: the last seen state is kept in `external_links`.

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde_json::json;

use super::{in_tx, Tudoli};
use crate::db::{self, ts, INBOX_KEY};
use crate::error::{Error, Result};
use crate::models::{
    Actor, ExternalLink, ExternalLinkFilter, NewTask, ProofroomFeed, ProofroomSyncResult,
    ProofroomTask, StatusCategory,
};

pub const SYSTEM: &str = "proofroom";
pub const CURSOR_KEY: &str = "proofroom.cursor";
pub const LAST_REPORT_KEY: &str = "proofroom.last_report_id";
pub const LAST_SYNC_KEY: &str = "proofroom.last_sync";

/// Parsed `status|version|verdict` state string.
#[derive(Debug, Default, PartialEq)]
struct State {
    status: String,
    version: Option<i64>,
    verdict: String,
}

impl State {
    fn of(t: &ProofroomTask) -> Self {
        State {
            status: t.status.clone(),
            version: t.version,
            verdict: t.verdict.clone().unwrap_or_default(),
        }
    }

    fn parse(s: &str) -> Self {
        let mut it = s.split('|');
        State {
            status: it.next().unwrap_or_default().to_string(),
            version: it.next().and_then(|v| v.parse().ok()),
            verdict: it.next().unwrap_or_default().to_string(),
        }
    }

    fn encode(&self) -> String {
        format!(
            "{}|{}|{}",
            self.status,
            self.version.map(|v| v.to_string()).unwrap_or_default(),
            self.verdict
        )
    }
}

fn link_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExternalLink> {
    Ok(ExternalLink {
        system: row.get("system")?,
        external_id: row.get("external_id")?,
        task_id: row.get("task_id")?,
        task_ref: row.get("task_ref")?,
        url: row.get("url")?,
        state: row.get("state")?,
        title: row.get("title")?,
        synced_at: db::parse_ts(&row.get::<_, String>("synced_at")?),
    })
}

const LINK_SELECT: &str = "SELECT l.*, p.key || '-' || t.number AS task_ref
    FROM external_links l JOIN tasks t ON t.id = l.task_id JOIN projects p ON p.id = t.project_id";

impl Tudoli {
    pub fn list_external_links(&self, filter: &ExternalLinkFilter) -> Result<Vec<ExternalLink>> {
        let task_id = match filter.task.as_deref().filter(|r| !r.trim().is_empty()) {
            Some(r) => Some(self.resolve_task(r)?),
            None => None,
        };
        let mut stmt = self.conn.prepare(&format!(
            "{LINK_SELECT} WHERE (?1 IS NULL OR l.task_id = ?1) AND (?2 IS NULL OR l.system = ?2)
             ORDER BY l.synced_at DESC LIMIT 1000"
        ))?;
        let rows = stmt.query_map(params![task_id, filter.system], link_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Apply one page of Proofroom's change feed. User-only: it stands for review decisions.
    pub fn apply_proofroom_sync(
        &self,
        actor: &Actor,
        feed: &ProofroomFeed,
    ) -> Result<ProofroomSyncResult> {
        if actor.is_agent() {
            return Err(Error::PermissionDenied {
                agent: actor.to_string(),
                action: "apply Proofroom sync".into(),
            });
        }
        in_tx(&self.conn, || {
            let mut out = ProofroomSyncResult {
                cursor: feed.cursor.clone(),
                ..Default::default()
            };
            for item in &feed.tasks {
                self.apply_proofroom_task(actor, item, &mut out)?;
            }
            self.apply_proofroom_reports(actor, feed, &mut out)?;
            let now = ts(Utc::now());
            if let Some(c) = &feed.cursor {
                self.put_setting_raw(CURSOR_KEY, &json!(c))?;
            }
            self.put_setting_raw(
                LAST_SYNC_KEY,
                &json!({
                    "at": now,
                    "changes": out.changes.len(),
                    "linked": out.linked.len(),
                    "reports": out.reports.len(),
                    "unknown_refs": out.unknown_refs,
                }),
            )?;
            Ok(out)
        })
    }

    fn apply_proofroom_task(
        &self,
        actor: &Actor,
        item: &ProofroomTask,
        out: &mut ProofroomSyncResult,
    ) -> Result<()> {
        let Some(reference) = item
            .external_ref
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
        else {
            return Ok(());
        };
        let Ok(task_id) = self.resolve_task(reference) else {
            if !out.unknown_refs.iter().any(|r| r == reference) {
                out.unknown_refs.push(reference.to_string());
            }
            return Ok(());
        };
        let external_id = item.id.to_string();
        let prev: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT task_id, state FROM external_links WHERE system = ?1 AND external_id = ?2",
                params![SYSTEM, external_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        // A link moved to another Tudoli task starts from scratch.
        let prev_state = match &prev {
            Some((tid, s)) if *tid == task_id => State::parse(s),
            _ => State::default(),
        };
        let task = self.task_by_id(task_id)?;
        if prev.as_ref().map(|(tid, _)| *tid) != Some(task_id) {
            out.linked.push(task.reference.clone());
            if let Some(url) = item.url.as_deref() {
                if !task.links.iter().any(|l| l == url) {
                    let mut links = task.links.clone();
                    links.push(url.to_string());
                    self.conn.execute(
                        "UPDATE tasks SET links = ?1 WHERE id = ?2",
                        params![serde_json::to_string(&links)?, task_id],
                    )?;
                }
            }
        }
        let state = State::of(item);
        let version = item.version.map(|v| format!(" v{v}")).unwrap_or_default();
        let url = item.url.clone().unwrap_or_default();
        let mut change: Option<String> = None;

        let returned_now = state.verdict == "returned"
            && !(prev_state.verdict == "returned" && prev_state.version == state.version);
        if returned_now {
            // Back to the agent queue: unclaimed Todo, keeping the assignee.
            let todo = self.default_status(task.project_id, StatusCategory::Todo)?;
            self.set_status(task_id, &todo)?;
            self.conn.execute(
                "UPDATE tasks SET claimed_by = NULL, claimed_at = NULL WHERE id = ?1",
                [task_id],
            )?;
            let mut body =
                format!("**Proofroom: returned{version}** — fix it and submit a new version.\n");
            for c in &item.feedback {
                body.push_str(&format!("\n- {}", c.body.trim().replace('\n', "\n  ")));
            }
            if !url.is_empty() {
                body.push_str(&format!("\n\n{url}"));
            }
            self.add_comment(actor, &task.reference, &body)?;
            self.close_review_request(actor, task_id, false)?;
            change = Some(format!(
                "{}: returned{version} → {}",
                task.reference, todo.name
            ));
        } else if state.status != prev_state.status || state.version != prev_state.version {
            match state.status.as_str() {
                "approved" | "in_game" => {
                    if task.category != StatusCategory::Done {
                        self.complete_task(actor, &task.reference)?;
                        change = Some(format!("{}: approved{version} → Done", task.reference));
                    }
                    self.close_review_request(actor, task_id, true)?;
                }
                "in_review" => {
                    let target = match self.review_status(task.project_id)? {
                        Some(s) => s,
                        None => self.default_status(task.project_id, StatusCategory::InProgress)?,
                    };
                    if task.status_id != target.id {
                        self.set_status(task_id, &target)?;
                    }
                    change = Some(format!(
                        "{}:{version} waiting for review → {}",
                        task.reference, target.name
                    ));
                }
                "in_progress" if task.category == StatusCategory::Todo => {
                    let doing = self.default_status(task.project_id, StatusCategory::InProgress)?;
                    self.set_status(task_id, &doing)?;
                    change = Some(format!("{}: in progress → {}", task.reference, doing.name));
                }
                _ => {}
            }
        }

        if let Some(summary) = &change {
            self.conn.execute(
                "UPDATE tasks SET updated_at = ?1, updated_by = ?2 WHERE id = ?3",
                params![ts(Utc::now()), actor.to_string(), task_id],
            )?;
            self.emit(
                actor,
                "task.proofroom",
                "task",
                Some(task_id),
                format!("Proofroom — {summary}"),
                json!({ "proofroom_id": item.id, "status": item.status, "version": item.version, "url": item.url }),
            )?;
            out.changes.push(summary.clone());
        }
        self.conn.execute(
            "INSERT INTO external_links (system, external_id, task_id, url, state, title, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(system, external_id) DO UPDATE SET task_id = excluded.task_id,
               url = excluded.url, state = excluded.state, title = excluded.title, synced_at = excluded.synced_at",
            params![
                SYSTEM,
                external_id,
                task_id,
                item.url,
                state.encode(),
                item.title,
                ts(Utc::now())
            ],
        )?;
        Ok(())
    }

    /// The decision was made in Proofroom: close a pending Tudoli review request of the task.
    fn close_review_request(&self, actor: &Actor, task_id: i64, approved: bool) -> Result<()> {
        let id: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM proposals WHERE kind = 'review' AND task_id = ?1 AND status = 'pending'",
                [task_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(id) = id else { return Ok(()) };
        let status = if approved { "approved" } else { "rejected" };
        self.conn.execute(
            "UPDATE proposals SET status = ?1, note = 'Decided in Proofroom', decided_at = ?2, decided_by = ?3
             WHERE id = ?4",
            params![status, ts(Utc::now()), actor.to_string(), id],
        )?;
        self.emit(
            actor,
            if approved {
                "proposal.approved"
            } else {
                "proposal.rejected"
            },
            "proposal",
            Some(id),
            format!("Review request #{id} {status} in Proofroom"),
            json!({ "note": "Decided in Proofroom" }),
        )?;
        Ok(())
    }

    fn apply_proofroom_reports(
        &self,
        actor: &Actor,
        feed: &ProofroomFeed,
        out: &mut ProofroomSyncResult,
    ) -> Result<()> {
        let last: Option<i64> = self.get_setting(LAST_REPORT_KEY)?.and_then(|v| v.as_i64());
        let mut max = last.unwrap_or(0);
        for r in feed.reports.iter().filter(|r| r.id > last.unwrap_or(0)) {
            max = max.max(r.id);
            // First sync: don't flood the Inbox with old reports that need nothing from you.
            if last.is_none() && r.waiting_for_review == 0 {
                continue;
            }
            let waiting = if r.waiting_for_review > 0 {
                format!(" — {} waiting for your review", r.waiting_for_review)
            } else {
                String::new()
            };
            let mut description = format!("{}\n", r.summary.trim());
            if !r.tasks.is_empty() {
                description.push('\n');
                for t in &r.tasks {
                    let reference = t
                        .external_ref
                        .as_deref()
                        .map(|x| format!(" ({x})"))
                        .unwrap_or_default();
                    description.push_str(&format!("- {}{reference} — {}\n", t.title, t.status));
                }
            }
            let title = format!(
                "Proofroom: {} finished work on {}{waiting}",
                r.agent, r.project.name
            );
            let task = self.create_task(
                actor,
                NewTask {
                    title: title.clone(),
                    description: Some(description),
                    project: Some(INBOX_KEY.to_string()),
                    links: r.url.iter().cloned().collect(),
                    ..Default::default()
                },
            )?;
            out.reports.push(format!("{} {title}", task.reference));
        }
        if max > last.unwrap_or(0) || last.is_none() {
            self.put_setting_raw(LAST_REPORT_KEY, &json!(max))?;
        }
        Ok(())
    }

    /// Bookkeeping settings written by the sync itself (no event: they change on every poll).
    fn put_setting_raw(&self, key: &str, value: &serde_json::Value) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value.to_string()],
        )?;
        Ok(())
    }
}
