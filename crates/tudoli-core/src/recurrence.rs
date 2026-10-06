//! Recurring tasks. Rules are stored as iCalendar RRULE strings (without DTSTART);
//! the task's due date acts as the anchor. Friendly forms are accepted on input.

use chrono::{DateTime, Local, Utc};
use rrule::{RRule, Tz, Unvalidated};

use crate::error::{Error, Result};

const WEEKDAYS: [(&str, &str); 7] = [
    ("mon", "MO"),
    ("tue", "TU"),
    ("wed", "WE"),
    ("thu", "TH"),
    ("fri", "FR"),
    ("sat", "SA"),
    ("sun", "SU"),
];

/// Normalize user input (`daily`, `every monday`, `weekdays`, `every 2 weeks`, `3d`,
/// `mon,thu`, or a raw `FREQ=...` rule) into a validated RRULE string.
pub fn normalize(input: &str) -> Result<String> {
    let raw = input.trim();
    let upper = raw.to_ascii_uppercase();
    if let Some(rule) = upper.strip_prefix("RRULE:").or(Some(upper.as_str())) {
        if rule.starts_with("FREQ=") {
            validate(rule)?;
            return Ok(rule.to_string());
        }
    }

    let lower = raw.to_ascii_lowercase().replace(['_', '-'], " ");
    let text = lower.trim();
    let text = text.strip_prefix("every").map(str::trim).unwrap_or(text);
    let rule = match text {
        "day" | "daily" => "FREQ=DAILY".to_string(),
        "week" | "weekly" => "FREQ=WEEKLY".to_string(),
        "month" | "monthly" => "FREQ=MONTHLY".to_string(),
        "year" | "yearly" | "annually" => "FREQ=YEARLY".to_string(),
        "weekday" | "weekdays" | "workday" | "workdays" => {
            "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".to_string()
        }
        "weekend" | "weekends" => "FREQ=WEEKLY;BYDAY=SA,SU".to_string(),
        "other day" => "FREQ=DAILY;INTERVAL=2".to_string(),
        "other week" | "biweekly" | "fortnight" => "FREQ=WEEKLY;INTERVAL=2".to_string(),
        _ => {
            if let Some(rule) = parse_interval(text) {
                rule
            } else if let Some(days) = parse_weekday_list(text) {
                format!("FREQ=WEEKLY;BYDAY={}", days.join(","))
            } else {
                return Err(Error::validation(format!(
                    "cannot understand recurrence '{raw}' (try: daily, weekdays, every monday, every 2 weeks, FREQ=...)"
                )));
            }
        }
    };
    validate(&rule)?;
    Ok(rule)
}

fn parse_interval(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (n, unit) = match words.as_slice() {
        [n, unit] => (n.parse::<u32>().ok()?, unit.to_string()),
        [single] => {
            let split = single.find(|c: char| !c.is_ascii_digit())?;
            let (n, unit) = single.split_at(split);
            (n.parse::<u32>().ok()?, unit.to_string())
        }
        _ => return None,
    };
    if n == 0 {
        return None;
    }
    let freq = match unit.trim_end_matches('s') {
        "d" | "day" => "DAILY",
        "w" | "wk" | "week" => "WEEKLY",
        "m" | "mo" | "month" => "MONTHLY",
        "y" | "yr" | "year" => "YEARLY",
        _ => return None,
    };
    Some(if n == 1 {
        format!("FREQ={freq}")
    } else {
        format!("FREQ={freq};INTERVAL={n}")
    })
}

fn parse_weekday_list(text: &str) -> Option<Vec<&'static str>> {
    let mut days = Vec::new();
    for part in text
        .split([',', ' ', '/'])
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != "and")
    {
        let code = WEEKDAYS
            .iter()
            .find(|(short, _)| part.len() >= 2 && short.starts_with(&part[..part.len().min(3)]))
            .map(|(_, code)| *code)?;
        if !days.contains(&code) {
            days.push(code);
        }
    }
    if days.is_empty() {
        return None;
    }
    // keep calendar order
    days.sort_by_key(|d| WEEKDAYS.iter().position(|(_, c)| c == d));
    Some(days)
}

fn parse_rule(rule: &str) -> Result<RRule<Unvalidated>> {
    rule.parse::<RRule<Unvalidated>>()
        .map_err(|e| Error::validation(format!("invalid recurrence rule '{rule}': {e}")))
}

fn validate(rule: &str) -> Result<()> {
    let anchor = Utc::now().with_timezone(&Tz::LOCAL);
    parse_rule(rule)?
        .build(anchor)
        .map(|_| ())
        .map_err(|e| Error::validation(format!("invalid recurrence rule '{rule}': {e}")))
}

/// First occurrence of `rule` (anchored at `anchor`) strictly after `after`.
pub fn next_occurrence(
    rule: &str,
    anchor: DateTime<Utc>,
    after: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>> {
    let start = anchor.with_timezone(&Tz::LOCAL);
    let set = parse_rule(rule)?
        .build(start)
        .map_err(|e| Error::validation(format!("invalid recurrence rule '{rule}': {e}")))?;
    // `after` may be inclusive, so take two and skip the boundary.
    let result = set.after(after.with_timezone(&Tz::LOCAL)).all(2);
    Ok(result
        .dates
        .into_iter()
        .map(|d| d.with_timezone(&Utc))
        .find(|d| *d > after))
}

/// Compute the due date of the next instance when a recurring task is completed.
pub fn next_due(
    rule: &str,
    due: Option<DateTime<Utc>>,
    all_day: bool,
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>> {
    let anchor = due.unwrap_or(now);
    // Never schedule the next instance in the past.
    let threshold = if all_day {
        let start_of_today = Local::now()
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|n| n.and_local_timezone(Local).earliest())
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or(now);
        anchor.max(start_of_today)
    } else {
        anchor.max(now)
    };
    next_occurrence(rule, anchor, threshold)
}

/// Short human description of an RRULE produced by [`normalize`].
pub fn describe(rule: &str) -> String {
    let mut freq = "";
    let mut interval = 1u32;
    let mut byday: Vec<&str> = Vec::new();
    for part in rule.split(';') {
        match part.split_once('=') {
            Some(("FREQ", f)) => freq = f,
            Some(("INTERVAL", i)) => interval = i.parse().unwrap_or(1),
            Some(("BYDAY", d)) => byday = d.split(',').collect(),
            _ => {}
        }
    }
    if freq == "WEEKLY" && interval == 1 {
        if byday == ["MO", "TU", "WE", "TH", "FR"] {
            return "every weekday".into();
        }
        if !byday.is_empty() {
            let names: Vec<String> = byday
                .iter()
                .filter_map(|code| WEEKDAYS.iter().find(|(_, c)| c == code))
                .map(|(short, _)| {
                    let mut s = short.to_string();
                    s[..1].make_ascii_uppercase();
                    s
                })
                .collect();
            return format!("every {}", names.join(", "));
        }
    }
    let unit = match freq {
        "DAILY" => "day",
        "WEEKLY" => "week",
        "MONTHLY" => "month",
        "YEARLY" => "year",
        "HOURLY" => "hour",
        _ => return rule.to_string(),
    };
    if interval == 1 {
        format!("every {unit}")
    } else {
        format!("every {interval} {unit}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone, Weekday};

    #[test]
    fn friendly_forms() {
        assert_eq!(normalize("daily").unwrap(), "FREQ=DAILY");
        assert_eq!(normalize("every day").unwrap(), "FREQ=DAILY");
        assert_eq!(
            normalize("Weekdays").unwrap(),
            "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"
        );
        assert_eq!(normalize("every monday").unwrap(), "FREQ=WEEKLY;BYDAY=MO");
        assert_eq!(normalize("thu,mon").unwrap(), "FREQ=WEEKLY;BYDAY=MO,TH");
        assert_eq!(
            normalize("every mon and fri").unwrap(),
            "FREQ=WEEKLY;BYDAY=MO,FR"
        );
        assert_eq!(
            normalize("every 2 weeks").unwrap(),
            "FREQ=WEEKLY;INTERVAL=2"
        );
        assert_eq!(normalize("3d").unwrap(), "FREQ=DAILY;INTERVAL=3");
        assert_eq!(normalize("1m").unwrap(), "FREQ=MONTHLY");
        assert_eq!(
            normalize("RRULE:FREQ=MONTHLY;BYMONTHDAY=15").unwrap(),
            "FREQ=MONTHLY;BYMONTHDAY=15"
        );
        assert!(normalize("whenever").is_err());
        assert!(normalize("FREQ=NOPE").is_err());
    }

    #[test]
    fn describes_rules() {
        assert_eq!(describe("FREQ=DAILY"), "every day");
        assert_eq!(describe("FREQ=WEEKLY;INTERVAL=2"), "every 2 weeks");
        assert_eq!(
            describe("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"),
            "every weekday"
        );
        assert_eq!(describe("FREQ=WEEKLY;BYDAY=MO,TH"), "every Mon, Thu");
    }

    #[test]
    fn next_occurrence_is_strictly_after() {
        let anchor = Utc.with_ymd_and_hms(2026, 10, 5, 9, 0, 0).unwrap(); // Monday
        let next = next_occurrence("FREQ=DAILY", anchor, anchor)
            .unwrap()
            .unwrap();
        assert_eq!(next, anchor + chrono::Duration::days(1));

        let next = next_occurrence("FREQ=WEEKLY;INTERVAL=2", anchor, anchor)
            .unwrap()
            .unwrap();
        assert_eq!(next, anchor + chrono::Duration::days(14));

        let far = anchor + chrono::Duration::days(30);
        let next = next_occurrence("FREQ=WEEKLY", anchor, far)
            .unwrap()
            .unwrap();
        assert!(next > far);
        assert_eq!(
            next.with_timezone(&Local).weekday(),
            anchor.with_timezone(&Local).weekday()
        );
    }

    #[test]
    fn next_due_never_in_past() {
        let now = Utc::now();
        let old = now - chrono::Duration::days(10);
        let next = next_due("FREQ=DAILY", Some(old), false, now)
            .unwrap()
            .unwrap();
        assert!(next > now);
        let next = next_due("FREQ=WEEKLY;BYDAY=FR", None, false, now)
            .unwrap()
            .unwrap();
        assert_eq!(next.with_timezone(&Local).weekday(), Weekday::Fri);
    }
}
