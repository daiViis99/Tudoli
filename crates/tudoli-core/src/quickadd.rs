//! Quick-add syntax shared by the UI input bar and `tudoli add`:
//!
//! `Fix login redirect #auth #bug !high @tomorrow_9:00 ^WEB ~weekdays >claude`
//!
//! | token        | meaning                                                |
//! |--------------|--------------------------------------------------------|
//! | `#tag`       | add tag                                                |
//! | `!high`      | priority (`!urgent !high !medium !low` or `!1`..`!4`)  |
//! | `@date`      | due date (`_` = space; a following time is included)   |
//! | `^KEY`       | project key                                            |
//! | `~rule`      | recurrence (`~daily`, `~every_monday`, `~2w`)          |
//! | `>who`       | assignee (`>me`, `>claude` → `agent:claude`, `>agent`) |
//!
//! Tokens that fail to parse stay part of the title.

use serde::{Deserialize, Serialize};

use crate::dates;
use crate::models::Priority;
use crate::recurrence;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Tag,
    Priority,
    Due,
    Project,
    Recurrence,
    Assignee,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub kind: TokenKind,
    /// Offsets in UTF-16 code units (for direct use in JavaScript).
    pub start: usize,
    pub end: usize,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QuickAdd {
    pub title: String,
    pub tags: Vec<String>,
    pub priority: Option<Priority>,
    pub due: Option<String>,
    pub due_preview: Option<dates::ParsedDate>,
    pub project: Option<String>,
    pub recurrence: Option<String>,
    pub assignee: Option<String>,
    pub tokens: Vec<Token>,
}

struct Word<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

fn words(input: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut utf16 = 0;
    let mut start: Option<(usize, usize)> = None; // (byte, utf16)
    for (byte, ch) in input.char_indices() {
        if ch.is_whitespace() {
            if let Some((b, u)) = start.take() {
                out.push(Word {
                    text: &input[b..byte],
                    start: u,
                    end: utf16,
                });
            }
        } else if start.is_none() {
            start = Some((byte, utf16));
        }
        utf16 += ch.len_utf16();
    }
    if let Some((b, u)) = start {
        out.push(Word {
            text: &input[b..],
            start: u,
            end: utf16,
        });
    }
    out
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '.' | ':' | '*'))
}

pub fn parse(input: &str) -> QuickAdd {
    let words = words(input);
    let mut qa = QuickAdd::default();
    let mut title: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = &words[i];
        let mut chars = w.text.chars();
        let sigil = chars.next().unwrap_or(' ');
        let rest = chars.as_str();
        let mut token = |kind, end, value: String| {
            qa.tokens.push(Token {
                kind,
                start: w.start,
                end,
                value,
            });
        };
        let consumed = match sigil {
            '#' if is_ident(rest) => {
                let tag = rest.trim_end_matches('.').to_string();
                if !qa.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
                    qa.tags.push(tag.clone());
                }
                token(TokenKind::Tag, w.end, tag);
                true
            }
            '!' if !rest.is_empty() => match rest.parse::<Priority>() {
                Ok(p) => {
                    qa.priority = Some(p);
                    token(TokenKind::Priority, w.end, p.as_str().to_string());
                    true
                }
                Err(_) => false,
            },
            '@' if !rest.is_empty() => {
                let mut text = rest.replace('_', " ");
                let mut end = w.end;
                // Include a following time token: "@tomorrow 9:00", "@fri 5pm"
                if let Some(next) = words.get(i + 1) {
                    let lower = next.text.to_ascii_lowercase();
                    if dates::parse_time(&lower, false).is_some()
                        && dates::parse(&format!("{text} {lower}")).is_ok()
                    {
                        text = format!("{text} {lower}");
                        end = next.end;
                        i += 1;
                    }
                }
                match dates::parse(&text) {
                    Ok(parsed) => {
                        qa.due = Some(text.clone());
                        qa.due_preview = Some(parsed);
                        token(TokenKind::Due, end, text);
                        true
                    }
                    Err(_) => false,
                }
            }
            '^' if is_ident(rest) => {
                qa.project = Some(rest.to_string());
                token(TokenKind::Project, w.end, rest.to_string());
                true
            }
            '~' if !rest.is_empty() => match recurrence::normalize(&rest.replace('_', " ")) {
                Ok(rule) => {
                    qa.recurrence = Some(rule.clone());
                    token(TokenKind::Recurrence, w.end, rule);
                    true
                }
                Err(_) => false,
            },
            '>' if is_ident(rest) => {
                let who = match rest.to_ascii_lowercase().as_str() {
                    "me" | "user" => "me".to_string(),
                    "agent" | "agents" | "ai" | "any" => "agent:*".to_string(),
                    other => format!("agent:{}", other.strip_prefix("agent:").unwrap_or(other)),
                };
                qa.assignee = Some(who.clone());
                token(TokenKind::Assignee, w.end, who);
                true
            }
            _ => false,
        };
        if !consumed {
            title.push(w.text);
        }
        i += 1;
    }
    qa.title = title.join(" ");
    qa
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_tokens() {
        let qa = parse("Fix login redirect #auth #bug !high @tomorrow 9:00 ^web ~weekdays >claude");
        assert_eq!(qa.title, "Fix login redirect");
        assert_eq!(qa.tags, vec!["auth", "bug"]);
        assert_eq!(qa.priority, Some(Priority::High));
        assert_eq!(qa.due.as_deref(), Some("tomorrow 9:00"));
        assert!(!qa.due_preview.unwrap().all_day);
        assert_eq!(qa.project.as_deref(), Some("web"));
        assert_eq!(
            qa.recurrence.as_deref(),
            Some("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR")
        );
        assert_eq!(qa.assignee.as_deref(), Some("agent:claude"));
        assert_eq!(qa.tokens.len(), 7);
    }

    #[test]
    fn keeps_unparseable_tokens_in_title() {
        let qa = parse("Email @someone about !important stuff #");
        assert_eq!(qa.title, "Email @someone about !important stuff #");
        assert!(qa.tokens.is_empty());
    }

    #[test]
    fn spans_are_utf16() {
        let qa = parse("Opravit čtení 😀 #ui");
        let tok = &qa.tokens[0];
        let utf16: Vec<u16> = "Opravit čtení 😀 #ui".encode_utf16().collect();
        assert_eq!(
            String::from_utf16(&utf16[tok.start..tok.end]).unwrap(),
            "#ui"
        );
        assert_eq!(qa.title, "Opravit čtení 😀");
    }

    #[test]
    fn numeric_priority_and_any_agent() {
        let qa = parse("Refactor !1 >agent ~every_2_weeks @fri");
        assert_eq!(qa.priority, Some(Priority::Urgent));
        assert_eq!(qa.assignee.as_deref(), Some("agent:*"));
        assert_eq!(qa.recurrence.as_deref(), Some("FREQ=WEEKLY;INTERVAL=2"));
        assert_eq!(qa.due.as_deref(), Some("fri"));
    }
}
