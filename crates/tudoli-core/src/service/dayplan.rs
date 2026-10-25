//! "Plan my day": propose time blocks for what is due, overdue or in progress, around what is
//! already on the calendar. Pure scheduling — no AI involved, so the result is predictable; the
//! assistant or an agent can explain or adjust it before it is applied.

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Utc};

use super::{in_tx, Tudoli};
use crate::db::ts;
use crate::error::{Error, Result};
use crate::models::{
    Actor, ApplyDayPlan, ApplyDayResult, Capability, DayBlock, DayHabit, DayLeftover, DayPlan,
    PlanDayRequest, Priority, StatusCategory, Task, TaskFilter, TaskPatch,
};

const DEFAULT_START: &str = "09:00";
const DEFAULT_END: &str = "18:00";
const DEFAULT_MIN: i64 = 30;
const DEFAULT_BREAK: i64 = 5;

fn parse_time(s: &str) -> Result<NaiveTime> {
    NaiveTime::parse_from_str(s.trim(), "%H:%M")
        .map_err(|_| Error::validation(format!("bad time '{s}' (use HH:MM)")))
}

fn local_dt(date: NaiveDate, time: NaiveTime) -> Result<DateTime<Utc>> {
    Local
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .map(|d| d.with_timezone(&Utc))
        .ok_or_else(|| Error::validation("that local time does not exist (daylight saving change)"))
}

fn local_date(dt: DateTime<Utc>) -> NaiveDate {
    dt.with_timezone(&Local).date_naive()
}

fn parse_date(input: Option<&str>, today: NaiveDate) -> Result<NaiveDate> {
    match input.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("today") => Ok(today),
        Some("tomorrow") => Ok(today + Duration::days(1)),
        Some(d) => NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| {
            Error::validation(format!("bad date '{d}' (YYYY-MM-DD, today or tomorrow)"))
        }),
    }
}

fn round_up(dt: DateTime<Utc>, minutes: i64) -> DateTime<Utc> {
    let secs = minutes * 60;
    let t = dt.timestamp();
    let rounded = (t + secs - 1).div_euclid(secs) * secs;
    Utc.timestamp_opt(rounded, 0).single().unwrap_or(dt)
}

type Slot = (DateTime<Utc>, DateTime<Utc>);

/// `window` minus `busy` (any order, may overlap).
fn free_slots(window: Slot, busy: &[Slot]) -> Vec<Slot> {
    let mut busy: Vec<Slot> = busy
        .iter()
        .filter(|(s, e)| *e > window.0 && *s < window.1)
        .cloned()
        .collect();
    busy.sort();
    let mut out = Vec::new();
    let mut cursor = window.0;
    for (s, e) in busy {
        if s > cursor {
            out.push((cursor, s.min(window.1)));
        }
        cursor = cursor.max(e);
    }
    if cursor < window.1 {
        out.push((cursor, window.1));
    }
    out
}

struct Candidate {
    task: Task,
    bucket: u8,
    reason: String,
    minutes: i64,
}

impl Tudoli {
    fn setting_str(&self, key: &str, default: &str) -> String {
        self.get_setting(key)
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| default.to_string())
    }

    fn setting_i64(&self, key: &str, default: i64) -> i64 {
        self.get_setting(key)
            .ok()
            .flatten()
            .and_then(|v| v.as_i64())
            .filter(|v| *v >= 0)
            .unwrap_or(default)
    }

    /// Propose a schedule for a day.
    pub fn plan_day(&self, actor: &Actor, req: PlanDayRequest) -> Result<DayPlan> {
        self.plan_day_at(actor, req, Local::now())
    }

    pub fn plan_day_at(
        &self,
        actor: &Actor,
        req: PlanDayRequest,
        now: DateTime<Local>,
    ) -> Result<DayPlan> {
        self.authorize(actor, Capability::Read, None)?;
        let today = now.date_naive();
        let date = parse_date(req.date.as_deref(), today)?;
        let start_t = parse_time(
            &req.start
                .unwrap_or_else(|| self.setting_str("plan.day_start", DEFAULT_START)),
        )?;
        let end_t = parse_time(
            &req.end
                .unwrap_or_else(|| self.setting_str("plan.day_end", DEFAULT_END)),
        )?;
        if end_t <= start_t {
            return Err(Error::validation(
                "the working day must end after it starts",
            ));
        }
        let default_min = self.setting_i64("plan.default_min", DEFAULT_MIN).max(5);
        let gap = Duration::minutes(self.setting_i64("plan.break_min", DEFAULT_BREAK));
        let day_start = local_dt(date, start_t)?;
        let day_end = local_dt(date, end_t)?;

        // Only the user's own work: not tasks reserved for agents.
        let open: Vec<Task> = self
            .list_tasks(
                actor,
                &TaskFilter {
                    sort: crate::models::SortKey::Due,
                    ..Default::default()
                },
            )?
            .into_iter()
            .filter(|t| !t.category.is_closed())
            .filter(|t| matches!(t.assignee.as_deref(), None | Some("me")))
            .filter(|t| t.claimed_by.is_none())
            .collect();

        let minutes_of = |t: &Task| t.estimate_min.filter(|m| *m > 0).unwrap_or(default_min);
        let block = |t: &Task, start, end, reason: &str| DayBlock {
            reference: t.reference.clone(),
            title: t.title.clone(),
            priority: t.priority,
            project_key: t.project_key.clone(),
            estimate_min: t.estimate_min,
            start,
            end,
            reason: reason.to_string(),
        };

        // What already has a time on this day.
        let mut fixed = Vec::new();
        let mut busy: Vec<Slot> = Vec::new();
        for t in &open {
            let Some(start) = t.scheduled_start else {
                continue;
            };
            if local_date(start) != date {
                continue;
            }
            let end = t
                .scheduled_end
                .filter(|e| *e > start)
                .unwrap_or(start + Duration::minutes(minutes_of(t)));
            busy.push((start, end));
            fixed.push(block(t, start, end, "already scheduled"));
        }
        fixed.sort_by_key(|b| b.start);

        // Candidates: overdue, due that day, or already in progress.
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut leftovers: Vec<DayLeftover> = Vec::new();
        let mut overdue = 0;
        let leftover = |t: &Task, reason: &str| DayLeftover {
            reference: t.reference.clone(),
            title: t.title.clone(),
            priority: t.priority,
            estimate_min: t.estimate_min,
            reason: reason.to_string(),
        };
        for t in &open {
            if t.scheduled_start.is_some_and(|s| local_date(s) == date) {
                continue; // already on the timeline
            }
            if t.scheduled_start.is_some_and(|s| local_date(s) > date) {
                continue; // deliberately planned for later
            }
            if t.subtasks_total > t.subtasks_done {
                continue; // its subtasks are the actual work
            }
            let due = t.due_at.map(local_date);
            let is_overdue = due.is_some_and(|d| d < date);
            let due_today = due == Some(date);
            let in_progress = t.category == StatusCategory::InProgress;
            if !(is_overdue || due_today || in_progress) {
                continue;
            }
            if is_overdue {
                overdue += 1;
            }
            if t.blocked {
                leftovers.push(leftover(t, "waiting for another task"));
                continue;
            }
            let (bucket, mut reason) = if is_overdue {
                (0, "overdue".to_string())
            } else if due_today {
                (1, "due today".to_string())
            } else {
                (2, "in progress".to_string())
            };
            if t.priority == Priority::Urgent {
                reason.push_str(", urgent");
            } else if t.priority == Priority::High {
                reason.push_str(", high priority");
            }
            // an urgent task due that day ranks with the overdue ones
            let bucket = if bucket > 0 && due_today && t.priority >= Priority::High {
                0
            } else {
                bucket
            };
            candidates.push(Candidate {
                minutes: minutes_of(t),
                task: t.clone(),
                bucket,
                reason,
            });
        }
        candidates.sort_by(|a, b| {
            a.bucket
                .cmp(&b.bucket)
                .then((b.task.priority as i64).cmp(&(a.task.priority as i64)))
                .then(a.task.due_at.cmp(&b.task.due_at))
                .then(a.minutes.cmp(&b.minutes))
        });

        // Room: today only what is left of the working day.
        let window_start = if date == today {
            day_start.max(round_up(now.with_timezone(&Utc), 15))
        } else {
            day_start
        };
        let window = (window_start, day_end);
        let mut slots = if window.0 < window.1 {
            free_slots(window, &busy)
        } else {
            Vec::new()
        };
        let free_min: i64 = slots.iter().map(|(s, e)| (*e - *s).num_minutes()).sum();

        let mut blocks = Vec::new();
        for c in candidates {
            let need = Duration::minutes(c.minutes);
            let spot = slots.iter().position(|(s, e)| *e - *s >= need);
            match spot {
                Some(i) => {
                    let (s, e) = slots[i];
                    let end = s + need;
                    blocks.push(block(&c.task, s, end, &c.reason));
                    let next = end + gap;
                    if next < e {
                        slots[i] = (next, e);
                    } else {
                        slots.remove(i);
                    }
                }
                None => leftovers.push(leftover(
                    &c.task,
                    if date == today && window.0 >= window.1 {
                        "the working day is over"
                    } else {
                        "no free time left"
                    },
                )),
            }
        }
        blocks.sort_by_key(|b| b.start);

        let habits_due = self
            .list_habits(actor, false, Some(date))?
            .into_iter()
            .filter(|h| h.due_today)
            .map(|h| DayHabit {
                id: h.id,
                name: h.name,
                streak: h.streak,
            })
            .collect();

        Ok(DayPlan {
            date: date.format("%Y-%m-%d").to_string(),
            day_start,
            day_end,
            planned_min: blocks.iter().map(|b| (b.end - b.start).num_minutes()).sum(),
            fixed_min: fixed.iter().map(|b| (b.end - b.start).num_minutes()).sum(),
            blocks,
            fixed,
            leftovers,
            habits_due,
            overdue,
            free_min,
        })
    }

    /// Put the chosen blocks on the calendar (and push other tasks to another day) atomically.
    pub fn apply_day_plan(&self, actor: &Actor, input: ApplyDayPlan) -> Result<ApplyDayResult> {
        if input.blocks.is_empty() && input.defer.is_empty() {
            return Err(Error::validation("nothing to apply"));
        }
        if input.blocks.len() + input.defer.len() > 200 {
            return Err(Error::validation("too many tasks in one plan"));
        }
        in_tx(&self.conn, || {
            let mut scheduled = Vec::new();
            for b in &input.blocks {
                let start = crate::dates::parse(&b.start)?.at;
                let end = crate::dates::parse(&b.end)?.at;
                if end <= start {
                    return Err(Error::validation(format!(
                        "{}: the block must end after it starts",
                        b.reference
                    )));
                }
                let task = self.update_task(
                    actor,
                    &b.reference,
                    TaskPatch {
                        scheduled_start: Some(Some(ts(start))),
                        scheduled_end: Some(Some(ts(end))),
                        ..Default::default()
                    },
                )?;
                scheduled.push(task.reference);
            }
            let mut deferred = Vec::new();
            let to = input.defer_to.clone().unwrap_or_else(|| "tomorrow".into());
            for r in &input.defer {
                let task = self.update_task(
                    actor,
                    r,
                    TaskPatch {
                        due: Some(Some(to.clone())),
                        ..Default::default()
                    },
                )?;
                deferred.push(task.reference);
            }
            Ok(ApplyDayResult {
                scheduled,
                deferred,
            })
        })
    }
}
