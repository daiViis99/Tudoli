//! Task dependencies and goal plans.

use chrono::Utc;
use rusqlite::params;
use serde_json::json;

use super::{in_tx, Tudoli};
use crate::db::ts;
use crate::error::{Error, Result};
use crate::models::{Actor, Capability, NewTask, PlanInput, PlanResult, Task};

const MAX_PLAN_STEPS: usize = 60;

impl Tudoli {
    /// Make `reference` wait for `blocked_by`.
    pub fn add_dependency(&self, actor: &Actor, reference: &str, blocked_by: &str) -> Result<Task> {
        let id = self.resolve_task(reference)?;
        let blocker_id = self.resolve_task(blocked_by)?;
        let task = self.task_by_id(id)?;
        let blocker = self.task_by_id(blocker_id)?;
        self.authorize(actor, Capability::Update, Some(task.project_id))?;
        self.authorize(actor, Capability::Read, Some(blocker.project_id))?;
        in_tx(&self.conn, || {
            if self.insert_dep(id, blocker_id)? {
                self.touch(actor, id)?;
                self.emit(
                    actor,
                    "task.dependency_added",
                    "task",
                    Some(id),
                    format!("{} is now blocked by {}", task.reference, blocker.reference),
                    json!({ "blocked_by": blocker.reference }),
                )?;
            }
            self.task_by_id(id)
        })
    }

    pub fn remove_dependency(
        &self,
        actor: &Actor,
        reference: &str,
        blocked_by: &str,
    ) -> Result<Task> {
        let id = self.resolve_task(reference)?;
        let blocker_id = self.resolve_task(blocked_by)?;
        let task = self.task_by_id(id)?;
        let blocker = self.task_by_id(blocker_id)?;
        self.authorize(actor, Capability::Update, Some(task.project_id))?;
        in_tx(&self.conn, || {
            let n = self.conn.execute(
                "DELETE FROM task_deps WHERE task_id = ?1 AND blocked_by_id = ?2",
                params![id, blocker_id],
            )?;
            if n > 0 {
                self.touch(actor, id)?;
                self.emit(
                    actor,
                    "task.dependency_removed",
                    "task",
                    Some(id),
                    format!(
                        "{} no longer waits for {}",
                        task.reference, blocker.reference
                    ),
                    json!({ "blocked_by": blocker.reference }),
                )?;
            }
            self.task_by_id(id)
        })
    }

    fn touch(&self, actor: &Actor, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET updated_at = ?1, updated_by = ?2 WHERE id = ?3",
            params![ts(Utc::now()), actor.to_string(), id],
        )?;
        Ok(())
    }

    /// Insert a dependency, rejecting self-dependencies and cycles. Returns false if it existed.
    /// Must run inside a transaction when combined with other writes.
    pub(crate) fn insert_dep(&self, task_id: i64, blocker_id: i64) -> Result<bool> {
        if task_id == blocker_id {
            return Err(Error::validation("a task cannot depend on itself"));
        }
        // Would the blocker (transitively) already wait for this task?
        let cycle: bool = self.conn.query_row(
            "WITH RECURSIVE upstream(id) AS (
                SELECT blocked_by_id FROM task_deps WHERE task_id = ?1
                UNION
                SELECT d.blocked_by_id FROM task_deps d JOIN upstream u ON d.task_id = u.id)
             SELECT EXISTS(SELECT 1 FROM upstream WHERE id = ?2)",
            params![blocker_id, task_id],
            |r| r.get(0),
        )?;
        if cycle {
            let (a, b) = (self.task_by_id(task_id)?, self.task_by_id(blocker_id)?);
            return Err(Error::validation(format!(
                "dependency cycle: {} already (indirectly) waits for {}",
                b.reference, a.reference
            )));
        }
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO task_deps (task_id, blocked_by_id, created_at) VALUES (?1, ?2, ?3)",
            params![task_id, blocker_id, ts(Utc::now())],
        )?;
        Ok(n > 0)
    }

    /// After `finished` was completed/cancelled, log which dependents became ready.
    pub(crate) fn emit_unblocked(&self, actor: &Actor, finished: i64) -> Result<()> {
        let dependents: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare("SELECT task_id FROM task_deps WHERE blocked_by_id = ?1")?;
            let rows = stmt.query_map([finished], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        if dependents.is_empty() {
            return Ok(());
        }
        let done = self.task_by_id(finished)?;
        for d in dependents {
            let t = self.task_by_id(d)?;
            if !t.blocked && !t.category.is_closed() {
                self.emit(
                    actor,
                    "task.unblocked",
                    "task",
                    Some(d),
                    format!("{} is ready — {} finished", t.reference, done.reference),
                    json!({ "finished": done.reference }),
                )?;
            }
        }
        Ok(())
    }

    /// Create a goal with dependent steps in one transaction (all or nothing).
    pub fn create_plan(&self, actor: &Actor, input: PlanInput) -> Result<PlanResult> {
        let goal = input.goal.trim().to_string();
        let parent_ref = input
            .parent
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        if goal.is_empty() && parent_ref.is_none() {
            return Err(Error::validation("plan goal is required"));
        }
        let n = input.steps.len();
        if n == 0 || n > MAX_PLAN_STEPS {
            return Err(Error::validation(format!(
                "a plan needs 1-{MAX_PLAN_STEPS} steps"
            )));
        }
        for (i, step) in input.steps.iter().enumerate() {
            if step.title.trim().is_empty() {
                return Err(Error::validation(format!("step {} has no title", i + 1)));
            }
            if let Some(bad) = step.depends_on.iter().find(|d| **d >= n || **d == i) {
                return Err(Error::validation(format!(
                    "step {} depends on invalid step index {bad} (valid: 0-{})",
                    i + 1,
                    n - 1
                )));
            }
        }
        in_tx(&self.conn, || {
            let goal_task = match parent_ref {
                Some(r) => {
                    let task = self.task_by_id(self.resolve_task(r)?)?;
                    self.authorize(actor, Capability::Create, Some(task.project_id))?;
                    if task.category.is_closed() {
                        return Err(Error::Conflict(format!(
                            "{} is already {}",
                            task.reference, task.status
                        )));
                    }
                    task
                }
                None => self.create_task(
                    actor,
                    NewTask {
                        title: goal.clone(),
                        description: input.description.clone(),
                        project: input.project.clone(),
                        priority: input.priority,
                        due: input.due.clone(),
                        tags: input.tags.clone(),
                        ..Default::default()
                    },
                )?,
            };
            let goal = if goal.is_empty() {
                goal_task.title.clone()
            } else {
                goal
            };
            let mut ids = Vec::with_capacity(n);
            for step in &input.steps {
                let t = self.create_task(
                    actor,
                    NewTask {
                        title: step.title.clone(),
                        description: step.description.clone(),
                        parent: Some(goal_task.reference.clone()),
                        priority: step.priority.or(input.priority),
                        estimate_min: step.estimate_min,
                        assignee: step.assignee.clone().or_else(|| input.assignee.clone()),
                        tags: step.tags.clone(),
                        due: step.due.clone(),
                        ..Default::default()
                    },
                )?;
                ids.push(t.id);
            }
            for (i, step) in input.steps.iter().enumerate() {
                for dep in &step.depends_on {
                    self.insert_dep(ids[i], ids[*dep])?;
                }
            }
            self.emit(
                actor,
                "plan.created",
                "task",
                Some(goal_task.id),
                format!(
                    "Planned {} \"{}\" in {} steps",
                    goal_task.reference, goal, n
                ),
                json!({ "ref": goal_task.reference, "steps": n }),
            )?;
            let steps = ids
                .iter()
                .map(|id| self.task_by_id(*id))
                .collect::<Result<Vec<_>>>()?;
            Ok(PlanResult {
                goal: self.task_by_id(goal_task.id)?,
                steps,
            })
        })
    }
}
