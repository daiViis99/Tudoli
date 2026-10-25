//! Human-friendly terminal output. Agents should use `--json` instead.

use chrono::{DateTime, Datelike, Local, Utc};
use owo_colors::{OwoColorize, Stream, Style};
use tudoli_core::{
    AgendaDay, Agent, Cadence, DayPlan, Event, Habit, Priority, Project, ProjectContext, Proposal,
    ProposalKind, ProposalStatus, Run, RunStatus, StatusCategory, Task, TaskDetail,
};

fn paint(text: impl std::fmt::Display, style: Style) -> String {
    let text = text.to_string();
    text.if_supports_color(Stream::Stdout, |t| t.style(style))
        .to_string()
}

fn dim(text: impl std::fmt::Display) -> String {
    paint(text, Style::new().dimmed())
}

pub fn when(dt: DateTime<Utc>, all_day: bool) -> String {
    let local = dt.with_timezone(&Local);
    let today = Local::now().date_naive();
    let date = local.date_naive();
    let days = (date - today).num_days();
    let day = match days {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        -1 => "yesterday".to_string(),
        2..=6 => local.format("%a").to_string(),
        _ if date.year() == today.year() => local.format("%b %-d").to_string(),
        _ => local.format("%b %-d %Y").to_string(),
    };
    if all_day {
        day
    } else {
        format!("{day} {}", local.format("%H:%M"))
    }
}

fn is_overdue(t: &Task) -> bool {
    let Some(due) = t.due_at else { return false };
    if t.category.is_closed() {
        return false;
    }
    if t.due_all_day {
        due.with_timezone(&Local).date_naive() < Local::now().date_naive()
    } else {
        due < Utc::now()
    }
}

fn status_mark(t: &Task) -> String {
    match t.category {
        StatusCategory::Todo => dim("○"),
        StatusCategory::InProgress => paint("◐", Style::new().blue()),
        StatusCategory::Done => paint("●", Style::new().green()),
        StatusCategory::Cancelled => paint("⊘", Style::new().red()),
    }
}

fn priority_label(p: Priority) -> Option<String> {
    match p {
        Priority::None => None,
        Priority::Low => Some(dim("!low")),
        Priority::Medium => Some(paint("!med", Style::new().yellow())),
        Priority::High => Some(paint("!high", Style::new().bright_red())),
        Priority::Urgent => Some(paint("!urgent", Style::new().red().bold())),
    }
}

pub fn task_line(t: &Task, indent: usize) -> String {
    let mut parts = vec![
        format!("{}{}", "  ".repeat(indent), status_mark(t)),
        paint(format!("{:<9}", t.reference), Style::new().cyan()),
    ];
    let title = if t.category.is_closed() {
        dim(&t.title)
    } else {
        t.title.clone()
    };
    parts.push(title);
    if let Some(p) = priority_label(t.priority) {
        parts.push(p);
    }
    if t.category == StatusCategory::InProgress || !["Todo", "Done"].contains(&t.status.as_str()) {
        parts.push(dim(format!("[{}]", t.status)));
    }
    for tag in &t.tags {
        parts.push(paint(format!("#{tag}"), Style::new().magenta()));
    }
    if let Some(due) = t.due_at {
        let text = format!("due {}", when(due, t.due_all_day));
        parts.push(if is_overdue(t) {
            paint(text, Style::new().red())
        } else {
            paint(text, Style::new().yellow())
        });
    }
    if let Some(s) = t.scheduled_start {
        parts.push(dim(format!("⏱ {}", when(s, false))));
    }
    if t.recurrence.is_some() {
        parts.push(dim("↻"));
    }
    if t.subtasks_total > 0 {
        parts.push(dim(format!("{}/{}", t.subtasks_done, t.subtasks_total)));
    }
    if t.blocked {
        parts.push(paint(
            format!("⛔ blocked by {}", t.blocked_by.join(", ")),
            Style::new().red(),
        ));
    }
    if let Some(c) = &t.claimed_by {
        parts.push(paint(
            format!("⚙ {}", c.trim_start_matches("agent:")),
            Style::new().blue(),
        ));
    } else if let Some(a) = &t.assignee {
        let who = if a == "agent:*" {
            "any agent"
        } else {
            a.trim_start_matches("agent:")
        };
        parts.push(dim(format!("→ {who}")));
    }
    parts.join(" ")
}

pub fn task_list(tasks: &[Task], tree: bool) {
    if tasks.is_empty() {
        println!("{}", dim("No tasks."));
        return;
    }
    if !tree {
        for t in tasks {
            println!("{}", task_line(t, 0));
        }
        return;
    }
    let ids: std::collections::HashSet<i64> = tasks.iter().map(|t| t.id).collect();
    fn walk(
        tasks: &[Task],
        parent: Option<i64>,
        depth: usize,
        ids: &std::collections::HashSet<i64>,
    ) {
        for t in tasks.iter().filter(|t| {
            t.parent_id == parent || (depth == 0 && t.parent_id.is_some_and(|p| !ids.contains(&p)))
        }) {
            println!("{}", task_line(t, depth));
            walk(tasks, Some(t.id), depth + 1, ids);
        }
    }
    walk(tasks, None, 0, &ids);
}

pub fn task_detail(d: &TaskDetail) {
    let t = &d.task;
    println!(
        "{} {}  {}",
        status_mark(t),
        paint(&t.reference, Style::new().cyan().bold()),
        paint(&t.title, Style::new().bold())
    );
    let mut meta = vec![format!("status: {}", t.status)];
    if t.priority != Priority::None {
        meta.push(format!("priority: {}", t.priority.as_str()));
    }
    if let Some(due) = t.due_at {
        meta.push(format!("due: {}", when(due, t.due_all_day)));
    }
    if let (Some(s), e) = (t.scheduled_start, t.scheduled_end) {
        let end = e
            .map(|e| format!(" – {}", e.with_timezone(&Local).format("%H:%M")))
            .unwrap_or_default();
        meta.push(format!("scheduled: {}{end}", when(s, false)));
    }
    if let Some(r) = &t.recurrence {
        meta.push(format!("repeats: {}", tudoli_core::recurrence::describe(r)));
    }
    if let Some(a) = &t.assignee {
        meta.push(format!("assignee: {a}"));
    }
    if let Some(c) = &t.claimed_by {
        meta.push(format!("claimed by: {c}"));
    }
    if let Some(e) = t.estimate_min {
        meta.push(format!("estimate: {e} min"));
    }
    println!("{}", dim(meta.join(" · ")));
    if !t.tags.is_empty() {
        println!(
            "{}",
            t.tags
                .iter()
                .map(|t| paint(format!("#{t}"), Style::new().magenta()))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    for (k, v) in &t.fields {
        println!(
            "{} {}",
            dim(format!("{k}:")),
            v.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string())
        );
    }
    if let Some(p) = &d.parent {
        println!("{} {} {}", dim("parent:"), p.reference, p.title);
    }
    if !t.description.is_empty() {
        println!("\n{}", t.description);
    }
    if !t.links.is_empty() {
        println!();
        for l in &t.links {
            println!("{} {l}", dim("↗"));
        }
    }
    if !d.blockers.is_empty() {
        println!("\n{}", paint("Blocked by", Style::new().bold()));
        for b in &d.blockers {
            println!("{}", task_line(b, 1));
        }
    }
    if !d.blocking.is_empty() {
        println!("\n{}", paint("Blocking", Style::new().bold()));
        for b in &d.blocking {
            println!("{}", task_line(b, 1));
        }
    }
    if !d.subtasks.is_empty() {
        println!("\n{}", paint("Subtasks", Style::new().bold()));
        for s in &d.subtasks {
            println!("{}", task_line(s, 1));
        }
    }
    if !d.reminders.is_empty() {
        println!("\n{}", paint("Reminders", Style::new().bold()));
        for r in &d.reminders {
            let state = if r.fired_at.is_some() { " (sent)" } else { "" };
            println!("  #{} {}{state}", r.id, when(r.remind_at, false));
        }
    }
    if !d.comments.is_empty() {
        println!("\n{}", paint("Comments", Style::new().bold()));
        for c in &d.comments {
            println!(
                "  {} {}",
                paint(&c.author, Style::new().blue()),
                dim(when(c.created_at, false))
            );
            for line in c.body.lines() {
                println!("    {line}");
            }
        }
    }
    println!(
        "\n{}",
        dim(format!(
            "created {} by {} · updated {} by {}",
            when(t.created_at, false),
            t.created_by,
            when(t.updated_at, false),
            t.updated_by
        ))
    );
}

pub fn projects(list: &[Project]) {
    for p in list {
        let repo = p
            .repo_path
            .as_deref()
            .map(|r| dim(format!("  {r}")))
            .unwrap_or_default();
        let archived = if p.archived {
            dim(" (archived)")
        } else {
            String::new()
        };
        println!(
            "{} {}{}  {}{}",
            paint(format!("{:<8}", p.key), Style::new().cyan()),
            p.name,
            archived,
            dim(format!("{} open", p.open_tasks)),
            repo
        );
    }
}

pub fn agenda(days: &[AgendaDay]) {
    if days.is_empty() {
        println!("{}", dim("Nothing due or scheduled."));
    }
    for d in days {
        let title = if d.overdue {
            paint("Overdue", Style::new().red().bold())
        } else {
            let label = when(
                d.date
                    .and_hms_opt(12, 0, 0)
                    .unwrap()
                    .and_local_timezone(Local)
                    .unwrap()
                    .with_timezone(&Utc),
                true,
            );
            paint(
                format!("{} · {}", d.date.format("%a %b %-d"), label),
                Style::new().bold(),
            )
        };
        println!("{title}");
        for t in &d.tasks {
            println!("{}", task_line(t, 1));
        }
        println!();
    }
}

pub fn events(list: &[Event]) {
    for e in list {
        let actor = if e.actor.starts_with("agent:") {
            paint(&e.actor, Style::new().blue())
        } else {
            dim(&e.actor)
        };
        println!(
            "{} {:<16} {}",
            dim(format!("{:>14}", when(e.ts, false))),
            actor,
            e.summary
        );
    }
}

pub fn proposals(list: &[Proposal]) {
    if list.is_empty() {
        println!("{}", dim("Nothing to review."));
    }
    for p in list {
        let mark = match p.status {
            ProposalStatus::Pending => paint("●", Style::new().yellow()),
            ProposalStatus::Approved => paint("✓", Style::new().green()),
            ProposalStatus::Rejected => paint("✗", Style::new().red()),
        };
        let kind = match p.kind {
            ProposalKind::Review => "review",
            ProposalKind::Change => "change",
        };
        println!(
            "{mark} {} {} {}  {}",
            paint(format!("#{:<4}", p.id), Style::new().cyan()),
            dim(format!("{kind:<6}")),
            paint(&p.actor, Style::new().blue()),
            p.summary
        );
        if let Some(note) = &p.note {
            println!("      {} {note}", dim("note:"));
        }
    }
}

fn run_mark(s: RunStatus) -> String {
    match s {
        RunStatus::Running => paint("▶", Style::new().blue()),
        RunStatus::Succeeded => paint("✓", Style::new().green()),
        RunStatus::Failed => paint("✗", Style::new().red()),
        RunStatus::Cancelled => dim("■"),
        RunStatus::Interrupted => paint("!", Style::new().yellow()),
    }
}

pub fn runs(list: &[Run]) {
    if list.is_empty() {
        println!("{}", dim("No runs yet."));
    }
    for r in list {
        println!(
            "{} {} {:<9} {:<10} {}  {}",
            run_mark(r.status),
            paint(format!("#{:<4}", r.id), Style::new().cyan()),
            r.task_ref,
            paint(&r.agent, Style::new().blue()),
            r.status.as_str(),
            dim(when(r.started_at, false))
        );
    }
}

pub fn run_summary(r: &Run) {
    println!(
        "{} run #{} — {} on {} {}",
        run_mark(r.status),
        r.id,
        r.agent,
        r.task_ref,
        r.status.as_str()
    );
    if let Some(code) = r.exit_code {
        println!("  exit code: {code}");
    }
    if let Some(b) = &r.branch {
        println!("  branch: {b}");
    }
    println!("  cwd: {}", r.cwd);
    println!("  log: {}", r.log_path);
    if let Some(e) = &r.error {
        println!("  error: {e}");
    }
}

pub fn agents(list: &[Agent]) {
    if list.is_empty() {
        println!("{}", dim("No agents have connected yet."));
    }
    for a in list {
        let p = &a.policy.permissions;
        let caps: Vec<String> = tudoli_core::Capability::ALL
            .iter()
            .map(|c| {
                if p.allows(*c) {
                    paint(c.as_str(), Style::new().green())
                } else {
                    dim(format!("-{}", c.as_str()))
                }
            })
            .collect();
        let scope = a
            .policy
            .projects
            .as_ref()
            .map(|s| format!(" projects: {}", s.join(",")))
            .unwrap_or_default();
        let custom = if a.custom { "" } else { " (default policy)" };
        println!(
            "{} [{}] {}{}{}  {}",
            paint(format!("{:<14}", a.name), Style::new().blue().bold()),
            a.policy.autonomy.as_str(),
            caps.join(" "),
            dim(scope),
            dim(custom),
            dim(format!("last seen {}", when(a.last_seen, false)))
        );
    }
}

pub fn context(c: &ProjectContext) {
    match &c.project {
        Some(p) => println!(
            "{} {}",
            paint(&p.key, Style::new().cyan().bold()),
            paint(&p.name, Style::new().bold())
        ),
        None => println!("{}", paint("All projects", Style::new().bold())),
    }
    let counts: Vec<String> = c.counts.iter().map(|(k, v)| format!("{k}: {v}")).collect();
    println!("{}", dim(counts.join(" · ")));
    for (title, tasks) in [
        ("In progress", &c.in_progress),
        ("Overdue", &c.overdue),
        ("Next up", &c.next_up),
        ("Agent queue", &c.agent_queue),
    ] {
        if !tasks.is_empty() {
            println!("\n{}", paint(title, Style::new().bold()));
            for t in tasks {
                println!("{}", task_line(t, 1));
            }
        }
    }
    if !c.recent_activity.is_empty() {
        println!("\n{}", paint("Recent activity", Style::new().bold()));
        events(&c.recent_activity);
    }
}

pub fn success(msg: impl std::fmt::Display) {
    println!("{} {msg}", paint("✓", Style::new().green()));
}

pub fn habits(list: &[Habit]) {
    if list.is_empty() {
        println!("No habits yet. Add one: tudoli habit add \"Run\" --times 3");
        return;
    }
    for h in list {
        let mark = if h.done_today {
            "●"
        } else if h.due_today {
            "○"
        } else {
            "·"
        };
        let dots: String = h
            .recent
            .iter()
            .map(|d| match (d.done, d.scheduled) {
                (true, _) => '■',
                (false, true) => '□',
                (false, false) => ' ',
            })
            .collect();
        let rhythm = match h.cadence {
            Cadence::Daily => "daily".to_string(),
            Cadence::Days => h.days.join(","),
            Cadence::Weekly => format!("{}/{} this week", h.week_count, h.target),
        };
        println!(
            "{mark} {:<3} {:<28} streak {:<3} {rhythm:<16} {dots}",
            h.id, h.name, h.streak
        );
    }
}

pub fn day_plan(p: &DayPlan) {
    use chrono::Local;
    let hm = |d: DateTime<Utc>| d.with_timezone(&Local).format("%H:%M").to_string();
    println!(
        "{}  {}–{}  ·  {} min planned, {} min fixed, {} min free",
        p.date,
        hm(p.day_start),
        hm(p.day_end),
        p.planned_min,
        p.fixed_min,
        p.free_min
    );
    let mut rows: Vec<(DateTime<Utc>, String)> = Vec::new();
    for b in &p.fixed {
        rows.push((
            b.start,
            format!(
                "{}–{}  ▪ {} {}  (scheduled)",
                hm(b.start),
                hm(b.end),
                b.reference,
                b.title
            ),
        ));
    }
    for b in &p.blocks {
        rows.push((
            b.start,
            format!(
                "{}–{}  ▫ {} {}  ({})",
                hm(b.start),
                hm(b.end),
                b.reference,
                b.title,
                b.reason
            ),
        ));
    }
    rows.sort();
    for (_, line) in rows {
        println!("  {line}");
    }
    if !p.habits_due.is_empty() {
        println!(
            "Habits: {}",
            p.habits_due
                .iter()
                .map(|h| h.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    for l in &p.leftovers {
        println!("  ✗ {} {} — {}", l.reference, l.title, l.reason);
    }
    if p.blocks.is_empty() && p.leftovers.is_empty() && p.fixed.is_empty() {
        println!("  Nothing is due. Enjoy the free day, or add tasks with a due date.");
    } else if p.blocks.is_empty() && p.leftovers.is_empty() {
        println!("  Everything for this day is already scheduled.");
    } else if !p.blocks.is_empty() {
        println!("Apply with: tudoli day {} --apply", p.date);
    }
}
