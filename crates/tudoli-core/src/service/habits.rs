//! Habits and routines: tick a day, keep a streak. Independent of tasks, shared by the app,
//! CLI, MCP server and voice assistant.

use std::collections::BTreeSet;

use chrono::{Datelike, Duration, Local, NaiveDate, Utc};
use rusqlite::{params, OptionalExtension};
use serde_json::json;

use super::{in_tx, Tudoli};
use crate::db::ts;
use crate::error::{Error, Result};
use crate::models::{Actor, Cadence, Capability, Habit, HabitDay, HabitPatch, NewHabit};

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const RECENT_DAYS: i64 = 14;

fn fmt(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn parse_day(s: &str, today: NaiveDate) -> Result<NaiveDate> {
    match s.trim().to_ascii_lowercase().as_str() {
        "" | "today" => Ok(today),
        "yesterday" => Ok(today - Duration::days(1)),
        other => NaiveDate::parse_from_str(other, "%Y-%m-%d").map_err(|_| {
            Error::validation(format!(
                "bad day '{s}' (use YYYY-MM-DD, today or yesterday)"
            ))
        }),
    }
}

fn normalize_days(days: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<usize> = Vec::new();
    for d in days {
        let key = d.trim().to_ascii_lowercase();
        let idx = WEEKDAYS
            .iter()
            .position(|w| key.starts_with(w))
            .ok_or_else(|| Error::validation(format!("unknown weekday '{d}' (mon..sun)")))?;
        if !out.contains(&idx) {
            out.push(idx);
        }
    }
    out.sort_unstable();
    Ok(out.into_iter().map(|i| WEEKDAYS[i].to_string()).collect())
}

fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(i64::from(d.weekday().num_days_from_monday()))
}

struct Shape<'a> {
    cadence: Cadence,
    days: &'a [String],
    target: i64,
    start: NaiveDate,
}

impl Shape<'_> {
    /// Does the habit apply to this day (daily / listed weekday)? Weekly habits apply on any day.
    fn scheduled(&self, d: NaiveDate) -> bool {
        if d < self.start {
            return false;
        }
        match self.cadence {
            Cadence::Daily | Cadence::Weekly => true,
            Cadence::Days => self
                .days
                .iter()
                .any(|w| w == WEEKDAYS[d.weekday().num_days_from_monday() as usize]),
        }
    }
}

/// `(current streak, best streak)` as of `today`. A day/week that is still open never breaks
/// the current streak.
fn streaks(shape: &Shape, checks: &BTreeSet<NaiveDate>, today: NaiveDate) -> (i64, i64) {
    match shape.cadence {
        Cadence::Daily | Cadence::Days => {
            let mut best = 0;
            let mut run = 0;
            let mut d = shape.start;
            let mut current = 0;
            while d <= today {
                if shape.scheduled(d) {
                    if checks.contains(&d) {
                        run += 1;
                        best = best.max(run);
                    } else if d < today {
                        run = 0;
                    }
                    // an unchecked `today` leaves the run as it is
                }
                d += Duration::days(1);
            }
            if run > 0 {
                current = run;
            }
            (current, best)
        }
        Cadence::Weekly => {
            let mut best = 0;
            let mut run = 0;
            let this_week = week_start(today);
            let mut w = week_start(shape.start);
            while w <= this_week {
                let n = (0..7)
                    .filter(|i| checks.contains(&(w + Duration::days(*i))))
                    .count() as i64;
                if n >= shape.target {
                    run += 1;
                    best = best.max(run);
                } else if w < this_week {
                    run = 0;
                }
                w += Duration::days(7);
            }
            (run, best)
        }
    }
}

impl Tudoli {
    fn habit_project_id(&self, key: Option<&str>) -> Result<Option<i64>> {
        match key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => Ok(Some(self.find_project(k)?.id)),
            None => Ok(None),
        }
    }

    fn load_habit(&self, id: i64, today: NaiveDate) -> Result<Habit> {
        let row = self
            .conn
            .query_row(
                "SELECT h.name, h.icon, h.color, p.key, h.cadence, h.days, h.target, h.start_date, h.archived
                 FROM habits h LEFT JOIN projects p ON p.id = h.project_id WHERE h.id = ?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, bool>(8)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| Error::not_found(format!("habit #{id}")))?;
        let (name, icon, color, project, cadence, days, target, start_date, archived) = row;
        let cadence: Cadence = cadence.parse()?;
        let days: Vec<String> = serde_json::from_str(&days).unwrap_or_default();
        let start = NaiveDate::parse_from_str(&start_date, "%Y-%m-%d").unwrap_or(today);
        let checks: BTreeSet<NaiveDate> = {
            let mut stmt = self
                .conn
                .prepare("SELECT day FROM habit_checks WHERE habit_id = ?1")?;
            let rows = stmt.query_map([id], |r| r.get::<_, String>(0))?;
            rows.filter_map(|d| d.ok())
                .filter_map(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
                .collect()
        };
        // Back-filled check-ins move the start back so they count.
        let start = checks.first().map_or(start, |first| start.min(*first));
        let shape = Shape {
            cadence,
            days: &days,
            target,
            start,
        };
        let (streak, best_streak) = streaks(&shape, &checks, today);
        let ws = week_start(today);
        let week_count = (0..7)
            .filter(|i| checks.contains(&(ws + Duration::days(*i))))
            .count() as i64;
        let done_today = checks.contains(&today);
        let due_today = match cadence {
            Cadence::Weekly => week_count < target && !done_today,
            _ => shape.scheduled(today) && !done_today,
        };
        let recent = (0..RECENT_DAYS)
            .rev()
            .map(|i| today - Duration::days(i))
            .map(|d| HabitDay {
                day: fmt(d),
                done: checks.contains(&d),
                scheduled: shape.scheduled(d),
            })
            .collect();
        Ok(Habit {
            id,
            name,
            icon,
            color,
            project,
            cadence,
            days,
            target,
            start_date,
            archived,
            today: fmt(today),
            done_today,
            due_today,
            streak,
            best_streak,
            week_count,
            total: checks.len() as i64,
            recent,
        })
    }

    /// Habits with streaks as of `today` (default: the local date).
    pub fn list_habits(
        &self,
        actor: &Actor,
        include_archived: bool,
        today: Option<NaiveDate>,
    ) -> Result<Vec<Habit>> {
        self.authorize(actor, Capability::Read, None)?;
        let today = today.unwrap_or_else(|| Local::now().date_naive());
        let ids: Vec<i64> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM habits WHERE (?1 OR archived = 0) ORDER BY archived, position, id",
            )?;
            let rows = stmt.query_map([include_archived], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        ids.into_iter()
            .map(|id| self.load_habit(id, today))
            .collect()
    }

    pub fn create_habit(&self, actor: &Actor, input: NewHabit) -> Result<Habit> {
        let project_id = self.habit_project_id(input.project.as_deref())?;
        self.authorize(actor, Capability::Create, project_id)?;
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::validation("habit name is required"));
        }
        let days = normalize_days(&input.days)?;
        let cadence = input.cadence.unwrap_or(if !days.is_empty() {
            Cadence::Days
        } else if input.target.is_some() {
            Cadence::Weekly
        } else {
            Cadence::Daily
        });
        if cadence == Cadence::Days && days.is_empty() {
            return Err(Error::validation("choose at least one weekday"));
        }
        let target = input
            .target
            .unwrap_or(if cadence == Cadence::Weekly { 3 } else { 1 });
        if !(1..=7).contains(&target) {
            return Err(Error::validation(
                "the weekly target must be between 1 and 7",
            ));
        }
        let today = Local::now().date_naive();
        in_tx(&self.conn, || {
            let now = ts(Utc::now());
            let position: f64 = self.conn.query_row(
                "SELECT COALESCE(MAX(position), 0) + 1 FROM habits",
                [],
                |r| r.get(0),
            )?;
            self.conn.execute(
                "INSERT INTO habits (name, icon, color, project_id, cadence, days, target, start_date, position, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                params![
                    name,
                    input.icon,
                    input.color,
                    project_id,
                    cadence.as_str(),
                    serde_json::to_string(&days)?,
                    target,
                    fmt(today),
                    position,
                    now
                ],
            )?;
            let id = self.conn.last_insert_rowid();
            self.emit(
                actor,
                "habit.created",
                "habit",
                Some(id),
                format!("Started habit {name}"),
                json!({}),
            )?;
            self.load_habit(id, today)
        })
    }

    pub fn update_habit(&self, actor: &Actor, id: i64, patch: HabitPatch) -> Result<Habit> {
        self.authorize(actor, Capability::Update, None)?;
        let today = Local::now().date_naive();
        let cur = self.load_habit(id, today)?;
        let name = patch
            .name
            .map(|n| n.trim().to_string())
            .unwrap_or(cur.name.clone());
        if name.is_empty() {
            return Err(Error::validation("habit name is required"));
        }
        let days = match &patch.days {
            Some(d) => normalize_days(d)?,
            None => cur.days.clone(),
        };
        let cadence = patch.cadence.unwrap_or(cur.cadence);
        if cadence == Cadence::Days && days.is_empty() {
            return Err(Error::validation("choose at least one weekday"));
        }
        let target = patch.target.unwrap_or(cur.target);
        if !(1..=7).contains(&target) {
            return Err(Error::validation(
                "the weekly target must be between 1 and 7",
            ));
        }
        in_tx(&self.conn, || {
            self.conn.execute(
                "UPDATE habits SET name = ?1, cadence = ?2, days = ?3, target = ?4, icon = ?5,
                 color = ?6, archived = ?7, updated_at = ?8 WHERE id = ?9",
                params![
                    name,
                    cadence.as_str(),
                    serde_json::to_string(&days)?,
                    target,
                    patch.icon.or(cur.icon.clone()),
                    patch.color.or(cur.color.clone()),
                    patch.archived.unwrap_or(cur.archived),
                    ts(Utc::now()),
                    id
                ],
            )?;
            self.emit(
                actor,
                "habit.updated",
                "habit",
                Some(id),
                format!("Edited habit {name}"),
                json!({}),
            )?;
            self.load_habit(id, today)
        })
    }

    pub fn delete_habit(&self, actor: &Actor, id: i64) -> Result<()> {
        self.authorize(actor, Capability::Delete, None)?;
        let habit = self.load_habit(id, Local::now().date_naive())?;
        in_tx(&self.conn, || {
            self.conn
                .execute("DELETE FROM habits WHERE id = ?1", [id])?;
            self.emit(
                actor,
                "habit.deleted",
                "habit",
                Some(id),
                format!("Deleted habit {}", habit.name),
                json!({}),
            )?;
            Ok(())
        })
    }

    /// Mark a habit done for a day (default today). Checking twice is harmless.
    pub fn check_habit(
        &self,
        actor: &Actor,
        id: i64,
        day: Option<&str>,
        note: Option<String>,
    ) -> Result<Habit> {
        self.authorize(actor, Capability::Update, None)?;
        let today = Local::now().date_naive();
        let habit = self.load_habit(id, today)?;
        let day = parse_day(day.unwrap_or(""), today)?;
        if day > today {
            return Err(Error::validation("you cannot check in for a future day"));
        }
        in_tx(&self.conn, || {
            let n = self.conn.execute(
                "INSERT OR IGNORE INTO habit_checks (habit_id, day, note, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, fmt(day), note, ts(Utc::now())],
            )?;
            if n > 0 {
                self.emit(
                    actor,
                    "habit.checked",
                    "habit",
                    Some(id),
                    format!("Did {} ({})", habit.name, fmt(day)),
                    json!({ "day": fmt(day) }),
                )?;
            }
            self.load_habit(id, today)
        })
    }

    pub fn uncheck_habit(&self, actor: &Actor, id: i64, day: Option<&str>) -> Result<Habit> {
        self.authorize(actor, Capability::Update, None)?;
        let today = Local::now().date_naive();
        let habit = self.load_habit(id, today)?;
        let day = parse_day(day.unwrap_or(""), today)?;
        in_tx(&self.conn, || {
            let n = self.conn.execute(
                "DELETE FROM habit_checks WHERE habit_id = ?1 AND day = ?2",
                params![id, fmt(day)],
            )?;
            if n > 0 {
                self.emit(
                    actor,
                    "habit.unchecked",
                    "habit",
                    Some(id),
                    format!("Unchecked {} ({})", habit.name, fmt(day)),
                    json!({ "day": fmt(day) }),
                )?;
            }
            self.load_habit(id, today)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    fn set(days: &[&str]) -> BTreeSet<NaiveDate> {
        days.iter().map(|s| d(s)).collect()
    }

    #[test]
    fn daily_streak_ignores_an_open_today_and_breaks_on_a_miss() {
        let shape = Shape {
            cadence: Cadence::Daily,
            days: &[],
            target: 1,
            start: d("2026-10-01"),
        };
        // 2026-10-05 is today and unchecked: the streak of 3 (02..04) is intact
        let checks = set(&["2026-10-02", "2026-10-03", "2026-10-04"]);
        assert_eq!(streaks(&shape, &checks, d("2026-10-05")), (3, 3));
        // checking today extends it
        let checks = set(&["2026-10-02", "2026-10-03", "2026-10-04", "2026-10-05"]);
        assert_eq!(streaks(&shape, &checks, d("2026-10-05")), (4, 4));
        // a missed day resets the current streak but keeps the best
        let checks = set(&["2026-10-01", "2026-10-02", "2026-10-04"]);
        assert_eq!(streaks(&shape, &checks, d("2026-10-05")), (1, 2));
    }

    #[test]
    fn weekday_habits_skip_other_days() {
        let days = vec!["mon".to_string(), "wed".to_string()];
        let shape = Shape {
            cadence: Cadence::Days,
            days: &days,
            target: 1,
            start: d("2026-10-05"), // a Monday
        };
        // Mon 5, Wed 7 done, Mon 12 done; today is Tue 13 → 3 in a row (Tue is not scheduled)
        let checks = set(&["2026-10-05", "2026-10-07", "2026-10-12"]);
        assert_eq!(streaks(&shape, &checks, d("2026-10-13")), (3, 3));
        // Wed 14 is today and still open: unchanged; Wed 14 passes unchecked → resets
        assert_eq!(streaks(&shape, &checks, d("2026-10-14")), (3, 3));
        assert_eq!(streaks(&shape, &checks, d("2026-10-15")), (0, 3));
    }

    #[test]
    fn weekly_target_counts_weeks() {
        let shape = Shape {
            cadence: Cadence::Weekly,
            days: &[],
            target: 2,
            start: d("2026-10-05"),
        };
        // week of 5th: 2 check-ins ✓, week of 12th: 2 ✓, current week (19th): 1 so far → open
        let checks = set(&[
            "2026-10-05",
            "2026-10-09",
            "2026-10-12",
            "2026-10-13",
            "2026-10-19",
        ]);
        assert_eq!(streaks(&shape, &checks, d("2026-10-20")), (2, 2));
        // a short past week resets
        let checks = set(&[
            "2026-10-05",
            "2026-10-09",
            "2026-10-12",
            "2026-10-19",
            "2026-10-20",
        ]);
        assert_eq!(streaks(&shape, &checks, d("2026-10-20")), (1, 1));
    }
}
