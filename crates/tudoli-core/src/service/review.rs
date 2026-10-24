//! Review inbox: agent autonomy levels, proposals and review requests.
//!
//! * `suggest`    — every mutating call by the agent is stored as a [`Proposal`] and returns a
//!   *success* response (`pending_review: true`) so agents don't retry in a loop.
//! * `review`     — changes apply, but finishing a task only moves it to **Review** and opens a
//!   review request; the user approves (→ Done) or rejects (→ back to work, with a note).
//! * `autonomous` — everything applies directly.
//!
//! Only the user can decide proposals; agents can only read their own.

use chrono::Utc;
use rusqlite::{params, params_from_iter, types::Value as SqlValue, OptionalExtension};
use serde_json::{json, Value};

use super::{in_tx, Tudoli};
use crate::api;
use crate::db::{self, ts};
use crate::error::{Error, Result};
use crate::models::{
    Actor, Autonomy, Capability, CompleteResult, Proposal, ProposalFilter, ProposalKind,
    ProposalStatus, Status, StatusCategory, Task,
};

/// Mutating methods that agents in `suggest` mode may still call: they don't change content.
const GATE_EXEMPT: &[&str] = &["add_comment", "claim_task", "release_task", "claim_next"];

fn summarize(method: &str, params: &Value) -> String {
    let text = |k: &str| {
        params
            .get(k)
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
    };
    let verb = match method {
        "create_task" | "quick_add" => "Create task",
        "update_task" => "Update",
        "complete_task" => "Complete",
        "reopen_task" => "Reopen",
        "delete_task" => "Delete",
        "schedule_task" => "Schedule",
        "create_plan" => "Plan",
        "add_dependency" => "Add dependency to",
        "remove_dependency" => "Remove dependency from",
        "create_project" => "Create project",
        "add_reminder" => "Add reminder to",
        other => return other.replace('_', " "),
    };
    let target = text("text")
        .or_else(|| text("title"))
        .or_else(|| text("goal"))
        .or_else(|| text("name"))
        .or_else(|| text("ref"))
        .or_else(|| text("task"));
    let mut out = match target {
        Some(t)
            if method == "update_task"
                || method.contains("dependency")
                || method == "schedule_task" =>
        {
            format!("{verb} {t}")
        }
        Some(t) => format!("{verb} “{t}”"),
        None => verb.to_string(),
    };
    if method == "update_task" || method == "schedule_task" {
        let changed: Vec<&str> = params
            .as_object()
            .map(|o| {
                o.keys()
                    .map(String::as_str)
                    .filter(|k| !matches!(*k, "ref" | "task" | "id"))
                    .collect()
            })
            .unwrap_or_default();
        if !changed.is_empty() {
            out.push_str(&format!(" ({})", changed.join(", ")));
        }
    }
    out
}

fn proposal_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Proposal> {
    let kind: String = row.get("kind")?;
    let status: String = row.get("status")?;
    let params: String = row.get("params")?;
    let result: Option<String> = row.get("result")?;
    Ok(Proposal {
        id: row.get("id")?,
        kind: if kind == "review" {
            ProposalKind::Review
        } else {
            ProposalKind::Change
        },
        actor: row.get("actor")?,
        task_ref: row.get("task_ref")?,
        method: row.get("method")?,
        params: serde_json::from_str(&params).unwrap_or(Value::Null),
        summary: row.get("summary")?,
        status: status.parse().unwrap_or(ProposalStatus::Pending),
        note: row.get("note")?,
        result: result.and_then(|r| serde_json::from_str(&r).ok()),
        created_at: db::parse_ts(&row.get::<_, String>("created_at")?),
        decided_at: db::parse_ts_opt(row.get("decided_at")?),
        decided_by: row.get("decided_by")?,
    })
}

const PROPOSAL_SELECT: &str = "SELECT pr.*, CASE WHEN t.id IS NULL THEN NULL ELSE p.key || '-' || t.number END AS task_ref
    FROM proposals pr LEFT JOIN tasks t ON t.id = pr.task_id LEFT JOIN projects p ON p.id = t.project_id";

impl Tudoli {
    pub fn autonomy_of(&self, actor: &Actor) -> Result<Autonomy> {
        match actor {
            Actor::User => Ok(Autonomy::Autonomous),
            Actor::Agent(name) => Ok(self.agent_policy(name)?.autonomy),
        }
    }

    /// True when `actor` finishes tasks only by requesting a review.
    pub(crate) fn needs_review(&self, actor: &Actor) -> Result<bool> {
        Ok(self.autonomy_of(actor)? != Autonomy::Autonomous)
    }

    /// Front-door check for `suggest` agents: store the call as a proposal instead of running it.
    /// Returns the response to hand back to the agent, or `None` when the call may proceed.
    pub fn gate(&self, actor: &Actor, method: &str, params: &Value) -> Result<Option<Value>> {
        let Actor::Agent(name) = actor else {
            return Ok(None);
        };
        if !api::is_mutating(method) || GATE_EXEMPT.contains(&method) || method == "decide_proposal"
        {
            return Ok(None);
        }
        self.authorize(actor, Capability::Read, None)?;
        if self.agent_policy(name)?.autonomy != Autonomy::Suggest {
            return Ok(None);
        }
        let summary = summarize(method, params);
        let task_id = ["ref", "task", "id"]
            .iter()
            .find_map(|k| params.get(*k).and_then(Value::as_str))
            .and_then(|r| self.resolve_task(r).ok());
        let id = in_tx(&self.conn, || {
            self.conn.execute(
                "INSERT INTO proposals (kind, actor, task_id, method, params, summary, created_at)
                 VALUES ('change', ?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    actor.to_string(),
                    task_id,
                    method,
                    params.to_string(),
                    summary,
                    ts(Utc::now())
                ],
            )?;
            let id = self.conn.last_insert_rowid();
            self.emit(
                actor,
                "proposal.created",
                "proposal",
                Some(id),
                format!("Proposes: {summary}"),
                json!({ "method": method }),
            )?;
            Ok(id)
        })?;
        Ok(Some(json!({
            "pending_review": true,
            "proposal_id": id,
            "summary": summary,
            "message": "Saved as a proposal. It takes effect only after the user approves it in Tudoli."
        })))
    }

    pub fn list_proposals(&self, actor: &Actor, filter: &ProposalFilter) -> Result<Vec<Proposal>> {
        self.authorize(actor, Capability::Read, None)?;
        let mut clauses = vec!["1 = 1".to_string()];
        let mut args: Vec<SqlValue> = Vec::new();
        if let Some(s) = filter.status {
            clauses.push("pr.status = ?".into());
            args.push(s.as_str().to_string().into());
        }
        // Agents only ever see their own proposals.
        let actor_filter = match actor {
            Actor::Agent(_) => Some(actor.to_string()),
            Actor::User => match filter.actor.as_deref() {
                None | Some("") => None,
                Some("agents") | Some("agent:*") => {
                    clauses.push("pr.actor LIKE 'agent:%'".into());
                    None
                }
                Some(a) => Some(a.parse::<Actor>()?.to_string()),
            },
        };
        if let Some(a) = actor_filter {
            clauses.push("pr.actor = ?".into());
            args.push(a.into());
        }
        let limit = filter.limit.unwrap_or(200).clamp(1, 1000);
        let sql = format!(
            "{PROPOSAL_SELECT} WHERE {} ORDER BY (pr.status = 'pending') DESC, pr.id DESC LIMIT {limit}",
            clauses.join(" AND ")
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), proposal_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_proposal(&self, id: i64) -> Result<Proposal> {
        self.conn
            .query_row(
                &format!("{PROPOSAL_SELECT} WHERE pr.id = ?1"),
                [id],
                proposal_from_row,
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("proposal #{id}")))
    }

    /// Approve or reject a proposal. Only the user may decide; agents cannot approve their own work.
    pub fn decide_proposal(
        &self,
        actor: &Actor,
        id: i64,
        approve: bool,
        note: Option<String>,
    ) -> Result<Proposal> {
        if let Actor::Agent(name) = actor {
            return Err(Error::PermissionDenied {
                agent: name.clone(),
                action: "approve or reject proposals".into(),
            });
        }
        let proposal = self.get_proposal(id)?;
        if proposal.status != ProposalStatus::Pending {
            return Err(Error::Conflict(format!(
                "proposal #{id} was already {}",
                proposal.status.as_str()
            )));
        }
        let note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        in_tx(&self.conn, || {
            let mut result: Option<Value> = None;
            match (proposal.kind, approve) {
                (ProposalKind::Change, true) => {
                    // Replay as the agent (its permissions still apply) with the gate bypassed.
                    let agent: Actor = proposal.actor.parse()?;
                    result = Some(api::dispatch_ungated(
                        self,
                        &agent,
                        &proposal.method,
                        proposal.params.clone(),
                    )?);
                }
                (ProposalKind::Review, true) => {
                    let task_ref = proposal
                        .task_ref
                        .as_deref()
                        .ok_or_else(|| Error::not_found("the task of this review request"))?;
                    result = Some(serde_json::to_value(self.complete_task(actor, task_ref)?)?);
                }
                (ProposalKind::Review, false) => {
                    if let Some(task_ref) = proposal.task_ref.as_deref() {
                        self.send_back(actor, task_ref, note.as_deref())?;
                    }
                }
                (ProposalKind::Change, false) => {}
            }
            let status = if approve {
                ProposalStatus::Approved
            } else {
                ProposalStatus::Rejected
            };
            self.conn.execute(
                "UPDATE proposals SET status = ?1, note = ?2, result = ?3, decided_at = ?4, decided_by = ?5
                 WHERE id = ?6",
                params![
                    status.as_str(),
                    note,
                    result.as_ref().map(|r| r.to_string()),
                    ts(Utc::now()),
                    actor.to_string(),
                    id
                ],
            )?;
            self.emit(
                actor,
                if approve {
                    "proposal.approved"
                } else {
                    "proposal.rejected"
                },
                "proposal",
                Some(id),
                format!(
                    "{} {}: {}",
                    if approve { "Approved" } else { "Rejected" },
                    proposal.actor,
                    proposal.summary
                ),
                json!({ "note": note }),
            )?;
            self.get_proposal(id)
        })
    }

    /// Rejected review: put the task back to work and tell the agent why.
    fn send_back(&self, actor: &Actor, task_ref: &str, note: Option<&str>) -> Result<()> {
        let id = self.resolve_task(task_ref)?;
        let task = self.task_by_id(id)?;
        let target = if task.claimed_by.is_some() {
            self.default_status(task.project_id, StatusCategory::InProgress)?
        } else {
            self.default_status(task.project_id, StatusCategory::Todo)?
        };
        self.set_status(id, &target)?;
        let body = match note {
            Some(n) => format!("**Review rejected** — {n}"),
            None => "**Review rejected** — please revisit this task.".to_string(),
        };
        self.add_comment(actor, task_ref, &body)?;
        Ok(())
    }

    /// The project's "Review" status (an in-progress status named Review), if it has one.
    pub(crate) fn review_status(&self, project_id: i64) -> Result<Option<Status>> {
        Ok(self.list_statuses(Some(project_id))?.into_iter().find(|s| {
            s.name.eq_ignore_ascii_case("review") && s.category == StatusCategory::InProgress
        }))
    }

    /// Open a review request for a task that is already in the Review status.
    pub(crate) fn record_review(&self, actor: &Actor, task_id: i64) -> Result<()> {
        let pending: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM proposals WHERE kind = 'review' AND task_id = ?1 AND status = 'pending')",
            [task_id],
            |r| r.get(0),
        )?;
        if pending {
            return Ok(());
        }
        let task = self.task_by_id(task_id)?;
        let summary = format!(
            "{} finished {} “{}” — review requested",
            actor, task.reference, task.title
        );
        self.conn.execute(
            "INSERT INTO proposals (kind, actor, task_id, method, params, summary, created_at)
             VALUES ('review', ?1, ?2, 'complete_task', ?3, ?4, ?5)",
            params![
                actor.to_string(),
                task_id,
                json!({ "ref": task.reference }).to_string(),
                summary,
                ts(Utc::now())
            ],
        )?;
        let pid = self.conn.last_insert_rowid();
        self.emit(
            actor,
            "task.review_requested",
            "task",
            Some(task_id),
            format!("{} is ready for review", task.reference),
            json!({ "proposal_id": pid }),
        )?;
        Ok(())
    }

    /// `complete_task` for agents that need a human to confirm: move to Review and ask.
    pub(crate) fn request_review(
        &self,
        actor: &Actor,
        task: &Task,
        review: &Status,
    ) -> Result<CompleteResult> {
        in_tx(&self.conn, || {
            if task.status_id != review.id {
                self.set_status(task.id, review)?;
            }
            self.conn.execute(
                "UPDATE tasks SET updated_at = ?1, updated_by = ?2 WHERE id = ?3",
                params![ts(Utc::now()), actor.to_string(), task.id],
            )?;
            self.record_review(actor, task.id)?;
            Ok(CompleteResult {
                task: self.task_by_id(task.id)?,
                next: None,
                review_requested: true,
            })
        })
    }
}
