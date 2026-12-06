use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::error::Error;

/// Who performs an operation. Every mutation is attributed to an actor.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Actor {
    User,
    Agent(String),
}

impl Actor {
    pub fn agent(name: impl Into<String>) -> Self {
        Actor::Agent(name.into())
    }

    pub fn is_agent(&self) -> bool {
        matches!(self, Actor::Agent(_))
    }
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Actor::User => f.write_str("user"),
            Actor::Agent(name) => write!(f, "agent:{name}"),
        }
    }
}

impl FromStr for Actor {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.is_empty() || s == "user" || s == "me" {
            return Ok(Actor::User);
        }
        let name = s.strip_prefix("agent:").unwrap_or(s);
        validate_agent_name(name)?;
        Ok(Actor::Agent(name.to_string()))
    }
}

pub fn validate_agent_name(name: &str) -> Result<(), Error> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '*'));
    if ok {
        Ok(())
    } else {
        Err(Error::validation(format!(
            "invalid agent name '{name}' (use letters, digits, '-', '_', '.')"
        )))
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    #[default]
    None = 0,
    Low = 1,
    Medium = 2,
    High = 3,
    Urgent = 4,
}

impl Priority {
    pub fn from_i64(v: i64) -> Self {
        match v {
            1 => Priority::Low,
            2 => Priority::Medium,
            3 => Priority::High,
            4.. => Priority::Urgent,
            _ => Priority::None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Priority::None => "none",
            Priority::Low => "low",
            Priority::Medium => "medium",
            Priority::High => "high",
            Priority::Urgent => "urgent",
        }
    }
}

impl FromStr for Priority {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "none" | "0" | "" => Priority::None,
            "low" | "l" | "4" | "p4" => Priority::Low,
            "medium" | "med" | "m" | "3" | "p3" => Priority::Medium,
            "high" | "h" | "2" | "p2" => Priority::High,
            "urgent" | "u" | "1" | "p1" | "critical" => Priority::Urgent,
            other => return Err(Error::validation(format!("unknown priority '{other}'"))),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusCategory {
    Todo,
    InProgress,
    Done,
    Cancelled,
}

impl StatusCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            StatusCategory::Todo => "todo",
            StatusCategory::InProgress => "in_progress",
            StatusCategory::Done => "done",
            StatusCategory::Cancelled => "cancelled",
        }
    }

    pub fn is_closed(self) -> bool {
        matches!(self, StatusCategory::Done | StatusCategory::Cancelled)
    }
}

impl FromStr for StatusCategory {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(
            match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
                "todo" | "open" => StatusCategory::Todo,
                "in_progress" | "doing" | "active" => StatusCategory::InProgress,
                "done" | "closed" | "completed" => StatusCategory::Done,
                "cancelled" | "canceled" => StatusCategory::Cancelled,
                other => {
                    return Err(Error::validation(format!(
                        "unknown status category '{other}'"
                    )))
                }
            },
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub key: String,
    pub description: Option<String>,
    pub repo_path: Option<String>,
    /// Id of the template the project was made from (`code`, `personal`, `home`, …).
    pub kind: String,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub archived: bool,
    pub position: f64,
    pub open_tasks: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NewProject {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Template id (see `list_project_templates`): adds its statuses, fields and starter tasks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub description: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub repo_path: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub color: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Status {
    pub id: i64,
    pub project_id: Option<i64>,
    pub name: String,
    pub category: StatusCategory,
    pub color: Option<String>,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewStatus {
    pub name: String,
    pub category: StatusCategory,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusPatch {
    pub name: Option<String>,
    pub category: Option<StatusCategory>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub color: Option<Option<String>>,
    pub position: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Task {
    pub id: i64,
    /// Human reference, e.g. `TUD-42`. Accepted anywhere a task is referenced.
    #[serde(rename = "ref")]
    pub reference: String,
    pub project_id: i64,
    pub project_key: String,
    pub number: i64,
    pub title: String,
    pub description: String,
    pub status_id: i64,
    pub status: String,
    pub category: StatusCategory,
    pub priority: Priority,
    pub parent_id: Option<i64>,
    pub due_at: Option<DateTime<Utc>>,
    pub due_all_day: bool,
    pub scheduled_start: Option<DateTime<Utc>>,
    pub scheduled_end: Option<DateTime<Utc>>,
    pub estimate_min: Option<i64>,
    pub assignee: Option<String>,
    pub claimed_by: Option<String>,
    pub claimed_at: Option<DateTime<Utc>>,
    pub recurrence: Option<String>,
    pub links: Vec<String>,
    pub tags: Vec<String>,
    pub fields: BTreeMap<String, Value>,
    /// References of tasks that must be finished first (only unresolved blockers).
    pub blocked_by: Vec<String>,
    /// True while at least one blocker is still open.
    pub blocked: bool,
    pub position: f64,
    pub subtasks_total: i64,
    pub subtasks_done: i64,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

/// Input for creating a task. Dates accept ISO 8601 or natural forms
/// (`today`, `tomorrow 9:00`, `fri`, `+3d`, ...). References accept `KEY-N` or numeric ids.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NewTask {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Project key, name or id. Defaults to the Inbox.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Status name. Defaults to the first `todo` status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// Parent task reference (creates a subtask; inherits the parent's project).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate_min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<String>,
    /// References of tasks that must be finished first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocked_by: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
}

/// Partial update. Absent field = unchanged, `null` = cleared.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub due: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub scheduled_start: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub scheduled_end: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub estimate_min: Option<Option<i64>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub assignee: Option<Option<String>>,
    #[serde(
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub recurrence: Option<Option<String>>,
    /// Replace all tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add_tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove_tags: Vec<String>,
    /// Add dependencies on these tasks.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add_blocked_by: Vec<String>,
    /// Remove dependencies on these tasks.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove_blocked_by: Vec<String>,
    /// Replace all links.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add_links: Vec<String>,
    /// Set custom fields by name (`null` removes the value).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
}

impl TaskPatch {
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.description.is_none()
            && self.project.is_none()
            && self.status.is_none()
            && self.priority.is_none()
            && self.parent.is_none()
            && self.due.is_none()
            && self.scheduled_start.is_none()
            && self.scheduled_end.is_none()
            && self.estimate_min.is_none()
            && self.assignee.is_none()
            && self.recurrence.is_none()
            && self.tags.is_none()
            && self.add_tags.is_empty()
            && self.remove_tags.is_empty()
            && self.add_blocked_by.is_empty()
            && self.remove_blocked_by.is_empty()
            && self.links.is_none()
            && self.add_links.is_empty()
            && self.fields.is_empty()
            && self.position.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Comment {
    pub id: i64,
    pub task_id: i64,
    pub author: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reminder {
    pub id: i64,
    pub task_id: i64,
    pub remind_at: DateTime<Utc>,
    pub fired_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DueReminder {
    pub reminder: Reminder,
    pub task: Task,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskDetail {
    #[serde(flatten)]
    pub task: Task,
    pub parent: Option<Task>,
    pub subtasks: Vec<Task>,
    /// Every task this one depends on (including finished ones).
    pub blockers: Vec<Task>,
    /// Tasks waiting for this one.
    pub blocking: Vec<Task>,
    pub comments: Vec<Comment>,
    pub reminders: Vec<Reminder>,
    pub history: Vec<Event>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompleteResult {
    pub task: Task,
    /// Next occurrence created for a recurring task.
    pub next: Option<Task>,
    /// The agent only asked for a review; the task is not done yet.
    #[serde(default)]
    pub review_requested: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub color: Option<String>,
    pub open_tasks: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    Number,
    Select,
    Date,
    Bool,
    Url,
}

impl FieldKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FieldKind::Text => "text",
            FieldKind::Number => "number",
            FieldKind::Select => "select",
            FieldKind::Date => "date",
            FieldKind::Bool => "bool",
            FieldKind::Url => "url",
        }
    }
}

impl FromStr for FieldKind {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        serde_json::from_value(Value::String(s.to_ascii_lowercase()))
            .map_err(|_| Error::validation(format!("unknown field kind '{s}'")))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FieldDef {
    pub id: i64,
    pub project_id: Option<i64>,
    pub name: String,
    pub kind: FieldKind,
    pub options: Vec<String>,
    pub position: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewFieldDef {
    pub name: String,
    pub kind: FieldKind,
    #[serde(default)]
    pub project_id: Option<i64>,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ViewLayout {
    #[default]
    List,
    Kanban,
    Calendar,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SavedView {
    pub id: i64,
    pub name: String,
    pub icon: Option<String>,
    pub layout: ViewLayout,
    pub filter: TaskFilter,
    pub group_by: Option<String>,
    pub position: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewInput {
    pub id: Option<i64>,
    pub name: String,
    pub icon: Option<String>,
    pub layout: ViewLayout,
    pub filter: TaskFilter,
    pub group_by: Option<String>,
    pub position: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    /// Manual order (position), the default.
    #[default]
    Manual,
    Priority,
    Due,
    Created,
    Updated,
    Title,
}

/// Task query used by the CLI, MCP tools and UI views.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TaskFilter {
    /// Project key, name or id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Status names (any of).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub status: Vec<String>,
    /// Status categories (any of). When empty and `include_closed` is false, closed tasks are hidden.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub category: Vec<StatusCategory>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub priority: Vec<Priority>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_priority: Option<Priority>,
    /// All listed tags must be present.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// `me`, `agent:<name>`, `agent:*` (any agent) or `none`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// `agent:<name>`, `any` or `none`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claimed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_before: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_due: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_to: Option<String>,
    /// Case-insensitive search in title, description and reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// Only subtasks of this task.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Only tasks without a parent.
    pub top_level: bool,
    pub include_closed: bool,
    /// `true` = only blocked tasks, `false` = only tasks that are ready to start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// Only tasks completed on/after this date (implies include_closed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_after: Option<String>,
    pub sort: SortKey,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Event {
    pub seq: i64,
    pub ts: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub entity: String,
    pub entity_id: Option<i64>,
    pub summary: String,
    pub data: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EventFilter {
    pub after_seq: Option<i64>,
    pub actor: Option<String>,
    pub entity: Option<String>,
    pub entity_id: Option<i64>,
    pub since: Option<String>,
    pub limit: Option<i64>,
}

/// What an agent is allowed to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentPermissions {
    pub read: bool,
    pub create: bool,
    pub update: bool,
    pub delete: bool,
    pub schedule: bool,
    pub claim: bool,
    pub comment: bool,
}

impl Default for AgentPermissions {
    /// Default policy: everything except deleting tasks.
    fn default() -> Self {
        AgentPermissions {
            read: true,
            create: true,
            update: true,
            delete: false,
            schedule: true,
            claim: true,
            comment: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Capability {
    Read,
    Create,
    Update,
    Delete,
    Schedule,
    Claim,
    Comment,
}

impl Capability {
    pub const ALL: [Capability; 7] = [
        Capability::Read,
        Capability::Create,
        Capability::Update,
        Capability::Delete,
        Capability::Schedule,
        Capability::Claim,
        Capability::Comment,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Capability::Read => "read",
            Capability::Create => "create",
            Capability::Update => "update",
            Capability::Delete => "delete",
            Capability::Schedule => "schedule",
            Capability::Claim => "claim",
            Capability::Comment => "comment",
        }
    }
}

impl FromStr for Capability {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Capability::ALL
            .into_iter()
            .find(|c| c.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| Error::validation(format!("unknown capability '{s}'")))
    }
}

impl AgentPermissions {
    pub fn allows(&self, cap: Capability) -> bool {
        match cap {
            Capability::Read => self.read,
            Capability::Create => self.create,
            Capability::Update => self.update,
            Capability::Delete => self.delete,
            Capability::Schedule => self.schedule,
            Capability::Claim => self.claim,
            Capability::Comment => self.comment,
        }
    }

    pub fn set(&mut self, cap: Capability, value: bool) {
        match cap {
            Capability::Read => self.read = value,
            Capability::Create => self.create = value,
            Capability::Update => self.update = value,
            Capability::Delete => self.delete = value,
            Capability::Schedule => self.schedule = value,
            Capability::Claim => self.claim = value,
            Capability::Comment => self.comment = value,
        }
    }

    pub fn all() -> Self {
        AgentPermissions {
            read: true,
            create: true,
            update: true,
            delete: true,
            schedule: true,
            claim: true,
            comment: true,
        }
    }

    pub fn none() -> Self {
        AgentPermissions {
            read: false,
            create: false,
            update: false,
            delete: false,
            schedule: false,
            claim: false,
            comment: false,
        }
    }
}

/// How much an agent may do without a human looking at it first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Autonomy {
    /// Changes are stored as proposals; nothing is applied until the user approves.
    Suggest,
    /// Changes apply immediately, but finishing a task only requests a review.
    Review,
    /// Everything applies immediately.
    Autonomous,
}

impl Autonomy {
    pub fn as_str(self) -> &'static str {
        match self {
            Autonomy::Suggest => "suggest",
            Autonomy::Review => "review",
            Autonomy::Autonomous => "autonomous",
        }
    }

    /// Used for policies stored before autonomy existed: behaviour stays unchanged.
    pub fn legacy() -> Self {
        Autonomy::Autonomous
    }
}

impl FromStr for Autonomy {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "suggest" | "propose" => Autonomy::Suggest,
            "review" | "supervised" => Autonomy::Review,
            "autonomous" | "auto" | "full" => Autonomy::Autonomous,
            other => {
                return Err(Error::validation(format!(
                    "unknown autonomy '{other}' (suggest, review, autonomous)"
                )))
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentPolicy {
    #[serde(flatten)]
    pub permissions: AgentPermissions,
    /// Restrict the agent to these project keys. `None` = all projects.
    #[serde(default)]
    pub projects: Option<Vec<String>>,
    #[serde(default = "Autonomy::legacy")]
    pub autonomy: Autonomy,
}

impl Default for AgentPolicy {
    /// Policy for new agents: everything except deleting, and a human reviews finished work.
    fn default() -> Self {
        AgentPolicy {
            permissions: AgentPermissions::default(),
            projects: None,
            autonomy: Autonomy::Review,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProposalKind {
    /// A change an agent in `suggest` mode wants to make.
    Change,
    /// An agent in `review` mode says a task is finished.
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProposalStatus {
    Pending,
    Approved,
    Rejected,
}

impl ProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProposalStatus::Pending => "pending",
            ProposalStatus::Approved => "approved",
            ProposalStatus::Rejected => "rejected",
        }
    }
}

impl FromStr for ProposalStatus {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "pending" | "open" => ProposalStatus::Pending,
            "approved" => ProposalStatus::Approved,
            "rejected" => ProposalStatus::Rejected,
            other => {
                return Err(Error::validation(format!(
                    "unknown proposal status '{other}'"
                )))
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Proposal {
    pub id: i64,
    pub kind: ProposalKind,
    pub actor: String,
    /// Reference of the task a review request is about (or the task a change targets).
    pub task_ref: Option<String>,
    pub method: String,
    pub params: Value,
    pub summary: String,
    pub status: ProposalStatus,
    /// Reason given when rejecting (visible to the agent).
    pub note: Option<String>,
    pub result: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
    pub decided_by: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProposalFilter {
    pub status: Option<ProposalStatus>,
    /// `agent:<name>` or `agents` (any agent).
    pub actor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Agent {
    pub name: String,
    /// Effective policy (custom or default).
    pub policy: AgentPolicy,
    /// True when the agent has its own policy instead of the default one.
    pub custom: bool,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    pub active_claims: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgendaDay {
    pub date: chrono::NaiveDate,
    pub overdue: bool,
    pub tasks: Vec<Task>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectContext {
    pub project: Option<Project>,
    pub counts: BTreeMap<String, i64>,
    pub in_progress: Vec<Task>,
    pub overdue: Vec<Task>,
    pub next_up: Vec<Task>,
    pub agent_queue: Vec<Task>,
    pub recent_activity: Vec<Event>,
}

/// Deserialize helper: absent → `None`, `null` → `Some(None)`, value → `Some(Some(v))`.
pub fn double_option<'de, T, D>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(de).map(Some)
}

/// One step of a plan created with `create_plan`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanStep {
    pub title: String,
    pub description: Option<String>,
    /// Zero-based indexes of earlier or later steps that must finish first.
    pub depends_on: Vec<usize>,
    pub priority: Option<Priority>,
    pub estimate_min: Option<i64>,
    pub assignee: Option<String>,
    pub tags: Vec<String>,
    pub due: Option<String>,
}

/// A goal broken down into dependent steps, created atomically.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanInput {
    /// Title of the goal task to create. Not needed with `parent`.
    pub goal: String,
    /// Plan *into* this existing task instead of creating a new goal: the steps become its
    /// subtasks (used when an agent plans a goal the user already created).
    pub parent: Option<String>,
    pub description: Option<String>,
    pub project: Option<String>,
    pub priority: Option<Priority>,
    pub due: Option<String>,
    pub tags: Vec<String>,
    /// Default assignee for the steps (e.g. `agent:*` to queue them for agents).
    pub assignee: Option<String>,
    pub steps: Vec<PlanStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanResult {
    pub goal: Task,
    pub steps: Vec<Task>,
}

/// What a run is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RunPurpose {
    /// The agent does the task.
    #[default]
    Work,
    /// The agent explores the repository and plans the goal into Tudoli (it changes no code).
    Plan,
}

impl RunPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            RunPurpose::Work => "work",
            RunPurpose::Plan => "plan",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// The process vanished without reporting (app closed, machine restarted).
    Interrupted,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Running => "running",
            RunStatus::Succeeded => "succeeded",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
            RunStatus::Interrupted => "interrupted",
        }
    }
}

impl FromStr for RunStatus {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "running" => RunStatus::Running,
            "succeeded" => RunStatus::Succeeded,
            "failed" => RunStatus::Failed,
            "cancelled" => RunStatus::Cancelled,
            "interrupted" => RunStatus::Interrupted,
            other => return Err(Error::validation(format!("unknown run status '{other}'"))),
        })
    }
}

/// An agent process Tudoli started for a task.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Run {
    pub id: i64,
    pub task_ref: String,
    pub task_title: String,
    pub agent: String,
    pub purpose: RunPurpose,
    pub command: String,
    pub cwd: String,
    pub worktree: Option<String>,
    pub branch: Option<String>,
    pub pid: Option<i64>,
    pub status: RunStatus,
    pub exit_code: Option<i64>,
    pub error: Option<String>,
    pub log_path: String,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RunFilter {
    pub status: Option<RunStatus>,
    /// Only runs for this task reference.
    pub task: Option<String>,
    pub limit: Option<i64>,
}

/// Start an agent on a task.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DispatchRequest {
    pub task: String,
    /// Agent name (identity, permissions and default command come from it).
    pub agent: String,
    /// Run in an isolated `git worktree` on branch `tudoli/<REF>` (default true).
    pub worktree: Option<bool>,
    /// Override the command template (`claude -p`, placeholders `{prompt}`, `{prompt_file}`, `{ref}`, `{cwd}`).
    pub command: Option<String>,
    /// `plan`: the agent plans the goal instead of doing it.
    pub purpose: RunPurpose,
}

/// Ask an agent to plan a goal: Tudoli creates the goal task, the agent reads the repository and
/// puts the plan (steps with dependencies) under it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanRequest {
    pub goal: String,
    pub description: Option<String>,
    pub project: Option<String>,
    /// Agent that does the planning (e.g. `claude`).
    pub agent: String,
    /// Isolated worktree for the planning run (default true; it only protects against stray edits).
    pub worktree: Option<bool>,
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStarted {
    pub task: Task,
    pub run: Run,
}

// ---------------------------------------------------------------- habits

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Cadence {
    /// Every day.
    #[default]
    Daily,
    /// Only on the listed weekdays.
    Days,
    /// `target` times per week, on any day.
    Weekly,
}

impl Cadence {
    pub fn as_str(self) -> &'static str {
        match self {
            Cadence::Daily => "daily",
            Cadence::Days => "days",
            Cadence::Weekly => "weekly",
        }
    }
}

impl FromStr for Cadence {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "daily" | "day" | "every day" => Ok(Cadence::Daily),
            "days" | "weekdays" | "custom" => Ok(Cadence::Days),
            "weekly" | "week" => Ok(Cadence::Weekly),
            other => Err(Error::validation(format!(
                "unknown cadence '{other}' (daily, days or weekly)"
            ))),
        }
    }
}

/// One day of a habit's recent history.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HabitDay {
    /// `YYYY-MM-DD`
    pub day: String,
    pub done: bool,
    /// False on days the habit does not apply to (other weekdays, before the start).
    pub scheduled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Habit {
    pub id: i64,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    /// Key of the project it belongs to, if any.
    pub project: Option<String>,
    pub cadence: Cadence,
    /// Weekdays (`mon`..`sun`) for the `days` cadence.
    pub days: Vec<String>,
    /// Times per week for the `weekly` cadence.
    pub target: i64,
    pub start_date: String,
    pub archived: bool,
    // ----- computed for the day the list was requested for
    pub today: String,
    pub done_today: bool,
    /// Still to do today (scheduled today and not done, or weekly target not reached).
    pub due_today: bool,
    /// Current streak: days (daily/days) or weeks (weekly) in a row.
    pub streak: i64,
    pub best_streak: i64,
    /// Check-ins this week (Monday to Sunday).
    pub week_count: i64,
    /// Total check-ins.
    pub total: i64,
    /// The last 14 days, oldest first.
    pub recent: Vec<HabitDay>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NewHabit {
    pub name: String,
    pub cadence: Option<Cadence>,
    /// `mon`..`sun` (implies the `days` cadence when `cadence` is omitted).
    pub days: Vec<String>,
    /// Times per week (implies the `weekly` cadence when `cadence` is omitted).
    pub target: Option<i64>,
    pub project: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HabitPatch {
    pub name: Option<String>,
    pub cadence: Option<Cadence>,
    pub days: Option<Vec<String>>,
    pub target: Option<i64>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub archived: Option<bool>,
}

// ---------------------------------------------------------------- daily plan

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanDayRequest {
    /// `YYYY-MM-DD`, `today` or `tomorrow` (default today).
    pub date: Option<String>,
    /// Working hours for this plan, `HH:MM` (default: settings `plan.day_start` / `plan.day_end`).
    pub start: Option<String>,
    pub end: Option<String>,
}

/// A task placed on the timeline of a day.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayBlock {
    #[serde(rename = "ref")]
    pub reference: String,
    pub title: String,
    pub priority: Priority,
    pub project_key: String,
    pub estimate_min: Option<i64>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Why the task made it into the plan ("overdue", "due today", "in progress", …).
    pub reason: String,
}

/// A task that is a candidate for the day but did not fit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayLeftover {
    #[serde(rename = "ref")]
    pub reference: String,
    pub title: String,
    pub priority: Priority,
    pub estimate_min: Option<i64>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayHabit {
    pub id: i64,
    pub name: String,
    pub streak: i64,
}

/// A proposed schedule for one day. Nothing is changed until `apply_day_plan`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DayPlan {
    pub date: String,
    pub day_start: DateTime<Utc>,
    pub day_end: DateTime<Utc>,
    /// Proposed new time blocks, in time order.
    pub blocks: Vec<DayBlock>,
    /// Tasks that already have a time on this day.
    pub fixed: Vec<DayBlock>,
    /// Candidates that did not fit (or that wait on others).
    pub leftovers: Vec<DayLeftover>,
    pub habits_due: Vec<DayHabit>,
    pub overdue: i64,
    pub planned_min: i64,
    pub fixed_min: i64,
    /// Working minutes left after fixed commitments (and, today, what already passed).
    pub free_min: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplyBlock {
    #[serde(rename = "ref")]
    pub reference: String,
    pub start: String,
    pub end: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplyDayPlan {
    pub blocks: Vec<ApplyBlock>,
    /// Tasks to push to another day instead (their due date moves).
    pub defer: Vec<String>,
    /// Target of `defer`: `tomorrow` (default), a weekday or a date.
    pub defer_to: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyDayResult {
    pub scheduled: Vec<String>,
    pub deferred: Vec<String>,
}

/// A Tudoli task linked to an item in an external tool (e.g. a Proofroom review task).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExternalLink {
    pub system: String,
    pub external_id: String,
    pub task_id: i64,
    pub task_ref: String,
    pub url: Option<String>,
    /// Last known state in the external tool, e.g. `in_review|2|pending` (status|version|verdict).
    pub state: String,
    pub title: Option<String>,
    pub synced_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExternalLinkFilter {
    /// Only links of this task (reference such as `WEB-12`).
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProofroomProject {
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProofroomComment {
    pub id: i64,
    pub body: String,
}

/// A linked Proofroom task as reported by its `/api/agent/sync` feed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProofroomTask {
    pub id: i64,
    /// The Tudoli reference the agent stored in Proofroom (e.g. `WEB-12`).
    pub external_ref: Option<String>,
    pub project: ProofroomProject,
    pub title: String,
    /// new | in_progress | in_review | returned | approved | in_game | cancelled
    pub status: String,
    pub integrated: bool,
    pub version: Option<i64>,
    /// Verdict of the latest version: pending | approved | returned | superseded.
    pub verdict: Option<String>,
    pub url: Option<String>,
    /// The reviewer's comments when the latest version was returned.
    pub feedback: Vec<ProofroomComment>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProofroomReportTask {
    pub id: i64,
    pub title: String,
    pub status: String,
    pub external_ref: Option<String>,
}

/// An agent's "I'm done" report in Proofroom.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProofroomReport {
    pub id: i64,
    pub agent: String,
    pub project: ProofroomProject,
    pub summary: String,
    pub url: Option<String>,
    pub waiting_for_review: i64,
    pub tasks: Vec<ProofroomReportTask>,
}

/// One page of Proofroom's sync feed, applied with `apply_proofroom_sync`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProofroomFeed {
    /// Pass back as `since` next time; stored in the `proofroom.cursor` setting.
    pub cursor: Option<String>,
    pub more: bool,
    pub tasks: Vec<ProofroomTask>,
    pub reports: Vec<ProofroomReport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProofroomSyncResult {
    /// Tasks linked for the first time.
    pub linked: Vec<String>,
    /// Human-readable changes applied to Tudoli tasks.
    pub changes: Vec<String>,
    /// References from Proofroom that match no Tudoli task.
    pub unknown_refs: Vec<String>,
    /// Inbox tasks created for agents' done reports.
    pub reports: Vec<String>,
    pub cursor: Option<String>,
}
