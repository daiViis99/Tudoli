//! Date parsing shared by the CLI, MCP tools, quick-add and the UI.
//!
//! Accepts ISO 8601 / RFC 3339 plus developer-friendly relative forms:
//! `today`, `tomorrow 9:00`, `fri`, `next monday`, `+3d`, `in 2 weeks`, `eow`,
//! `2026-10-12 14:30`, `12.10.`, `oct 12 5pm`, ...

use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, Months, NaiveDate, NaiveDateTime, NaiveTime,
    TimeZone, Utc, Weekday,
};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedDate {
    pub at: DateTime<Utc>,
    /// True when only a date (no time of day) was given.
    pub all_day: bool,
}

/// Parse using the system local timezone and the current time.
pub fn parse(input: &str) -> Result<ParsedDate> {
    parse_at(input, Local::now())
}

/// Parse relative to `now` (in `now`'s timezone). Used directly by tests.
pub fn parse_at<Tz: TimeZone>(input: &str, now: DateTime<Tz>) -> Result<ParsedDate> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err(Error::validation("empty date"));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Ok(ParsedDate {
            at: dt.with_timezone(&Utc),
            all_day: false,
        });
    }

    let tz = now.timezone();
    let local_now = now.naive_local();
    let today = local_now.date();
    let normalized = raw.to_ascii_lowercase().replace(['_', ','], " ");
    let mut words: Vec<&str> = normalized.split_whitespace().collect();
    while let Some(first) = words.first() {
        if matches!(*first, "on" | "at" | "by" | "due") {
            words.remove(0);
        } else {
            break;
        }
    }
    if words.is_empty() {
        return Err(invalid(raw));
    }

    // Exact time: now
    if words == ["now"] {
        return Ok(ParsedDate {
            at: now.with_timezone(&Utc),
            all_day: false,
        });
    }
    // ISO date with time in one token: 2026-10-12T14:30
    if words.len() == 1 {
        for fmt in ["%Y-%m-%dt%H:%M", "%Y-%m-%dt%H:%M:%S"] {
            if let Ok(dt) = NaiveDateTime::parse_from_str(words[0], fmt) {
                return to_utc(&tz, dt.date(), Some(dt.time()), raw);
            }
        }
    }

    // Trailing time of day ("tomorrow 9:00", "+2d at 5pm")
    let mut time = None;
    if words.len() >= 2 {
        if let Some((t, consumed)) = parse_time_suffix(&words) {
            time = Some(t);
            words.truncate(words.len() - consumed);
            if words.last() == Some(&"at") {
                words.pop();
            }
        }
    } else if let Some(t) = parse_time(words[0], false) {
        // Only a time: today at that time
        return to_utc(&tz, today, Some(t), raw);
    }

    if let Some(offset) = parse_offset(&words) {
        return match offset {
            Offset::Exact(_) if time.is_some() => Err(invalid(raw)),
            Offset::Exact(d) => Ok(ParsedDate {
                at: (now + d).with_timezone(&Utc),
                all_day: false,
            }),
            Offset::Date(f) => {
                let date = f(today).ok_or_else(|| invalid(raw))?;
                to_utc(&tz, date, time, raw)
            }
        };
    }

    let date = parse_date_words(&words, today).ok_or_else(|| invalid(raw))?;
    to_utc(&tz, date, time, raw)
}

fn invalid(raw: &str) -> Error {
    Error::validation(format!(
        "cannot understand date '{raw}' (try: today, tomorrow 9:00, fri, +3d, 2026-10-12 14:30)"
    ))
}

fn to_utc<Tz: TimeZone>(
    tz: &Tz,
    date: NaiveDate,
    time: Option<NaiveTime>,
    raw: &str,
) -> Result<ParsedDate> {
    let naive = date.and_time(time.unwrap_or(NaiveTime::MIN));
    let local = match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) => dt,
        LocalResult::Ambiguous(dt, _) => dt,
        LocalResult::None => tz
            .from_local_datetime(&(naive + Duration::hours(1)))
            .earliest()
            .ok_or_else(|| invalid(raw))?,
    };
    Ok(ParsedDate {
        at: local.with_timezone(&Utc),
        all_day: time.is_none(),
    })
}

enum Offset {
    Exact(Duration),
    Date(Box<dyn Fn(NaiveDate) -> Option<NaiveDate>>),
}

fn parse_offset(words: &[&str]) -> Option<Offset> {
    let (n, unit) = match words {
        [single] => {
            let rest = single.strip_prefix('+')?;
            let split = rest.find(|c: char| !c.is_ascii_digit())?;
            let (n, unit) = rest.split_at(split);
            (n.parse::<i64>().ok()?, unit.to_string())
        }
        ["in", "a" | "an", unit] => (1, unit.to_string()),
        ["in", n, unit] => (n.parse::<i64>().ok()?, unit.to_string()),
        _ => return None,
    };
    let unit = unit.trim_end_matches('s');
    Some(match unit {
        "min" | "minute" => Offset::Exact(Duration::minutes(n)),
        "h" | "hr" | "hour" => Offset::Exact(Duration::hours(n)),
        "d" | "day" => Offset::Date(Box::new(move |d| d.checked_add_signed(Duration::days(n)))),
        "w" | "wk" | "week" => {
            Offset::Date(Box::new(move |d| d.checked_add_signed(Duration::weeks(n))))
        }
        "m" | "mo" | "mon" | "month" => Offset::Date(Box::new(move |d| {
            d.checked_add_months(Months::new(u32::try_from(n).ok()?))
        })),
        "y" | "yr" | "year" => Offset::Date(Box::new(move |d| {
            d.checked_add_months(Months::new(u32::try_from(n * 12).ok()?))
        })),
        _ => return None,
    })
}

/// Try to parse a time from the end of `words`; returns the time and number of words consumed.
fn parse_time_suffix(words: &[&str]) -> Option<(NaiveTime, usize)> {
    let last = *words.last()?;
    if let Some(t) = parse_time(last, words.get(words.len() - 2) == Some(&"at")) {
        return Some((t, 1));
    }
    // "5 pm"
    if words.len() >= 3 && matches!(last, "am" | "pm") {
        let joined = format!("{}{}", words[words.len() - 2], last);
        if let Some(t) = parse_time(&joined, false) {
            return Some((t, 2));
        }
    }
    None
}

/// Parse `9:30`, `09:30:00`, `9am`, `9:30pm`, `noon`, `midnight`; bare hours only if `allow_bare`.
pub fn parse_time(s: &str, allow_bare: bool) -> Option<NaiveTime> {
    match s {
        "noon" => return NaiveTime::from_hms_opt(12, 0, 0),
        "midnight" => return Some(NaiveTime::MIN),
        "morning" => return NaiveTime::from_hms_opt(9, 0, 0),
        "evening" => return NaiveTime::from_hms_opt(18, 0, 0),
        _ => {}
    }
    let (body, meridiem) = if let Some(b) = s.strip_suffix("am") {
        (b, Some(false))
    } else if let Some(b) = s.strip_suffix("pm") {
        (b, Some(true))
    } else {
        (s, None)
    };
    let mut parts = body.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = match parts.next() {
        Some(p) if p.len() == 2 => p.parse().ok()?,
        Some(_) => return None,
        None if meridiem.is_some() || allow_bare => 0,
        None => return None,
    };
    let sec: u32 = match parts.next() {
        Some(p) => p.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    let h = match meridiem {
        Some(pm) => {
            if !(1..=12).contains(&h) {
                return None;
            }
            (h % 12) + if pm { 12 } else { 0 }
        }
        None => h,
    };
    NaiveTime::from_hms_opt(h, m, sec)
}

fn parse_weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "mon" | "monday" => Weekday::Mon,
        "tue" | "tues" | "tuesday" => Weekday::Tue,
        "wed" | "wednesday" => Weekday::Wed,
        "thu" | "thur" | "thurs" | "thursday" => Weekday::Thu,
        "fri" | "friday" => Weekday::Fri,
        "sat" | "saturday" => Weekday::Sat,
        "sun" | "sunday" => Weekday::Sun,
        _ => return None,
    })
}

fn parse_month(s: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    if s.len() < 3 {
        return None;
    }
    MONTHS
        .iter()
        .position(|m| s.starts_with(m))
        .map(|i| i as u32 + 1)
}

/// Next occurrence of `wd` strictly after `from`.
pub fn next_weekday(from: NaiveDate, wd: Weekday) -> NaiveDate {
    let diff =
        (7 + wd.num_days_from_monday() as i64 - from.weekday().num_days_from_monday() as i64) % 7;
    from + Duration::days(if diff == 0 { 7 } else { diff })
}

fn parse_date_words(words: &[&str], today: NaiveDate) -> Option<NaiveDate> {
    match words {
        ["today" | "tod" | "tonight"] => Some(today),
        ["tomorrow" | "tmr" | "tmrw" | "tom"] => today.succ_opt(),
        ["yesterday"] => today.pred_opt(),
        ["next", "week"] => Some(next_weekday(today, Weekday::Mon)),
        ["next", "month"] => NaiveDate::from_ymd_opt(today.year(), today.month(), 1)?
            .checked_add_months(Months::new(1)),
        ["eow"] | ["end", "of", "week"] => {
            if today.weekday() == Weekday::Fri {
                Some(today)
            } else {
                Some(next_weekday(today, Weekday::Fri))
            }
        }
        ["eom"] | ["end", "of", "month"] => {
            NaiveDate::from_ymd_opt(today.year(), today.month(), 1)?
                .checked_add_months(Months::new(1))?
                .pred_opt()
        }
        [w] if parse_weekday(w).is_some() => Some(next_weekday(today, parse_weekday(w)?)),
        ["next" | "this", w] if parse_weekday(w).is_some() => {
            Some(next_weekday(today, parse_weekday(w)?))
        }
        [single] => parse_numeric_date(single, today),
        [a, b] => {
            // "oct 12" / "12 oct"
            if let (Some(m), Ok(d)) = (parse_month(a), b.trim_end_matches('.').parse::<u32>()) {
                return upcoming_md(today, m, d);
            }
            if let (Ok(d), Some(m)) = (a.trim_end_matches('.').parse::<u32>(), parse_month(b)) {
                return upcoming_md(today, m, d);
            }
            None
        }
        [a, b, y] => {
            let y: i32 = y.parse().ok()?;
            if let (Some(m), Ok(d)) = (parse_month(a), b.trim_end_matches('.').parse::<u32>()) {
                return NaiveDate::from_ymd_opt(y, m, d);
            }
            if let (Ok(d), Some(m)) = (a.trim_end_matches('.').parse::<u32>(), parse_month(b)) {
                return NaiveDate::from_ymd_opt(y, m, d);
            }
            None
        }
        _ => None,
    }
}

fn parse_numeric_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    for fmt in ["%Y-%m-%d", "%Y/%m/%d", "%d.%m.%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, fmt) {
            return Some(d);
        }
    }
    // "12.10." or "12.10"
    let trimmed = s.trim_end_matches('.');
    let mut parts = trimmed.split('.');
    let d: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    upcoming_md(today, m, d)
}

/// The next date (today or later) with the given month/day.
fn upcoming_md(today: NaiveDate, month: u32, day: u32) -> Option<NaiveDate> {
    let this_year = NaiveDate::from_ymd_opt(today.year(), month, day)?;
    if this_year >= today {
        Some(this_year)
    } else {
        NaiveDate::from_ymd_opt(today.year() + 1, month, day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    // Tuesday 2026-10-06 10:00 at UTC+2
    fn now() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(2 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 10, 6, 10, 0, 0)
            .unwrap()
    }

    fn local(input: &str) -> (String, bool) {
        let p = parse_at(input, now()).unwrap();
        let tz = FixedOffset::east_opt(2 * 3600).unwrap();
        (
            p.at.with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string(),
            p.all_day,
        )
    }

    #[test]
    fn relative_days() {
        assert_eq!(local("today"), ("2026-10-06 00:00".into(), true));
        assert_eq!(local("tomorrow"), ("2026-10-07 00:00".into(), true));
        assert_eq!(local("tomorrow 9:00"), ("2026-10-07 09:00".into(), false));
        assert_eq!(local("tomorrow at 5pm"), ("2026-10-07 17:00".into(), false));
        assert_eq!(local("tmr_9am"), ("2026-10-07 09:00".into(), false));
        assert_eq!(local("+3d"), ("2026-10-09 00:00".into(), true));
        assert_eq!(local("in 2 weeks"), ("2026-10-20 00:00".into(), true));
        assert_eq!(local("+1m"), ("2026-11-06 00:00".into(), true));
        assert_eq!(local("+2h"), ("2026-10-06 12:00".into(), false));
        assert_eq!(local("in 30 minutes"), ("2026-10-06 10:30".into(), false));
        assert_eq!(local("+2d 09:30"), ("2026-10-08 09:30".into(), false));
        assert_eq!(
            local("in 1 week at 5pm"),
            ("2026-10-13 17:00".into(), false)
        );
    }

    #[test]
    fn weekdays_and_keywords() {
        assert_eq!(local("fri").0, "2026-10-09 00:00");
        assert_eq!(local("tue").0, "2026-10-13 00:00"); // strictly after today
        assert_eq!(local("next monday 14:30").0, "2026-10-12 14:30");
        assert_eq!(local("next week").0, "2026-10-12 00:00");
        assert_eq!(local("next month").0, "2026-11-01 00:00");
        assert_eq!(local("eow").0, "2026-10-09 00:00");
        assert_eq!(local("eom").0, "2026-10-31 00:00");
        assert_eq!(local("17:45"), ("2026-10-06 17:45".into(), false));
    }

    #[test]
    fn absolute_forms() {
        assert_eq!(local("2026-12-24").0, "2026-12-24 00:00");
        assert_eq!(local("2026-12-24 18:00").0, "2026-12-24 18:00");
        assert_eq!(local("2026-12-24T18:00").0, "2026-12-24 18:00");
        assert_eq!(local("24.12.").0, "2026-12-24 00:00");
        assert_eq!(local("1.2.").0, "2027-02-01 00:00");
        assert_eq!(local("24.12.2027").0, "2027-12-24 00:00");
        assert_eq!(local("oct 12 5pm").0, "2026-10-12 17:00");
        assert_eq!(local("12 jan").0, "2027-01-12 00:00");
        let p = parse_at("2026-10-10T08:00:00Z", now()).unwrap();
        assert_eq!(p.at.to_rfc3339(), "2026-10-10T08:00:00+00:00");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_at("someday maybe", now()).is_err());
        assert!(parse_at("", now()).is_err());
        assert!(parse_at("32.13.", now()).is_err());
    }
}
