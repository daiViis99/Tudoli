// Mirrors the serde models in crates/tudoli-core/src/models.rs

export type Priority = "none" | "low" | "medium" | "high" | "urgent";
export type StatusCategory = "todo" | "in_progress" | "done" | "cancelled";
export type ViewLayout = "list" | "kanban" | "calendar";
export type SortKey = "manual" | "priority" | "due" | "created" | "updated" | "title";
export type FieldKind = "text" | "number" | "select" | "date" | "bool" | "url";
export type Autonomy = "suggest" | "review" | "autonomous";
export type Capability = "read" | "create" | "update" | "delete" | "schedule" | "claim" | "comment";

export const PRIORITIES: Priority[] = ["urgent", "high", "medium", "low", "none"];
export const CAPABILITIES: Capability[] = ["read", "create", "update", "delete", "schedule", "claim", "comment"];

export interface Project {
  id: number;
  name: string;
  key: string;
  description: string | null;
  repo_path: string | null;
  /** Template the project came from: code, personal, home, health, finance, travel, learning, shopping. */
  kind: string;
  color: string | null;
  icon: string | null;
  archived: boolean;
  position: number;
  open_tasks: number;
  created_at: string;
  updated_at: string;
}

export interface Status {
  id: number;
  project_id: number | null;
  name: string;
  category: StatusCategory;
  color: string | null;
  position: number;
}

export interface Task {
  id: number;
  ref: string;
  project_id: number;
  project_key: string;
  number: number;
  title: string;
  description: string;
  status_id: number;
  status: string;
  category: StatusCategory;
  priority: Priority;
  parent_id: number | null;
  due_at: string | null;
  due_all_day: boolean;
  scheduled_start: string | null;
  scheduled_end: string | null;
  estimate_min: number | null;
  assignee: string | null;
  claimed_by: string | null;
  claimed_at: string | null;
  recurrence: string | null;
  links: string[];
  tags: string[];
  fields: Record<string, unknown>;
  /** References of unresolved blockers. */
  blocked_by: string[];
  blocked: boolean;
  position: number;
  subtasks_total: number;
  subtasks_done: number;
  created_by: string;
  updated_by: string;
  created_at: string;
  updated_at: string;
  completed_at: string | null;
}

export interface Comment {
  id: number;
  task_id: number;
  author: string;
  body: string;
  created_at: string;
}

export interface Reminder {
  id: number;
  task_id: number;
  remind_at: string;
  fired_at: string | null;
}

export interface TudoliEvent {
  seq: number;
  ts: string;
  actor: string;
  action: string;
  entity: string;
  entity_id: number | null;
  summary: string;
  data: Record<string, unknown>;
}

export interface TaskDetail extends Task {
  parent: Task | null;
  subtasks: Task[];
  blockers: Task[];
  blocking: Task[];
  comments: Comment[];
  reminders: Reminder[];
  history: TudoliEvent[];
}

export interface TaskFilter {
  project?: string | null;
  status?: string[];
  category?: StatusCategory[];
  priority?: Priority[];
  min_priority?: Priority | null;
  tags?: string[];
  assignee?: string | null;
  claimed_by?: string | null;
  due_before?: string | null;
  due_after?: string | null;
  has_due?: boolean | null;
  scheduled_from?: string | null;
  scheduled_to?: string | null;
  search?: string | null;
  parent?: string | null;
  top_level?: boolean;
  include_closed?: boolean;
  blocked?: boolean | null;
  completed_after?: string | null;
  sort?: SortKey;
  limit?: number | null;
}

export interface NewTask {
  title: string;
  description?: string;
  project?: string;
  status?: string;
  priority?: Priority;
  parent?: string;
  due?: string;
  scheduled_start?: string;
  scheduled_end?: string;
  estimate_min?: number;
  assignee?: string;
  recurrence?: string;
  tags?: string[];
  links?: string[];
  fields?: Record<string, unknown>;
  reminders?: string[];
  blocked_by?: string[];
  position?: number;
}

/** Partial update: omitted = unchanged, null = clear. */
export interface TaskPatch {
  title?: string;
  description?: string;
  project?: string;
  status?: string;
  priority?: Priority;
  parent?: string | null;
  due?: string | null;
  scheduled_start?: string | null;
  scheduled_end?: string | null;
  estimate_min?: number | null;
  assignee?: string | null;
  recurrence?: string | null;
  tags?: string[];
  add_tags?: string[];
  remove_tags?: string[];
  add_blocked_by?: string[];
  remove_blocked_by?: string[];
  links?: string[];
  add_links?: string[];
  fields?: Record<string, unknown>;
  position?: number;
}

export interface Tag {
  id: number;
  name: string;
  color: string | null;
  open_tasks: number;
}

export interface FieldDef {
  id: number;
  project_id: number | null;
  name: string;
  kind: FieldKind;
  options: string[];
  position: number;
}

export interface SavedView {
  id: number;
  name: string;
  icon: string | null;
  layout: ViewLayout;
  filter: TaskFilter;
  group_by: string | null;
  position: number;
}

export interface AgentPolicy {
  read: boolean;
  create: boolean;
  update: boolean;
  delete: boolean;
  schedule: boolean;
  claim: boolean;
  comment: boolean;
  projects: string[] | null;
  autonomy: Autonomy;
}

export interface Agent {
  name: string;
  policy: AgentPolicy;
  custom: boolean;
  first_seen: string;
  last_seen: string;
  active_claims: number;
}

export interface AgendaDay {
  date: string;
  overdue: boolean;
  tasks: Task[];
}

export interface CompleteResult {
  task: Task;
  next: Task | null;
  review_requested: boolean;
}

export type TokenKind = "tag" | "priority" | "due" | "project" | "recurrence" | "assignee";

export interface QuickAddToken {
  kind: TokenKind;
  start: number;
  end: number;
  value: string;
}

export interface QuickAdd {
  title: string;
  tags: string[];
  priority: Priority | null;
  due: string | null;
  due_preview: { at: string; all_day: boolean } | null;
  project: string | null;
  recurrence: string | null;
  assignee: string | null;
  tokens: QuickAddToken[];
}

export interface DueReminder {
  reminder: Reminder;
  task: Task;
}

export interface ApiError {
  code: string;
  message: string;
}

export interface PlanStep {
  title: string;
  description?: string;
  depends_on?: number[];
  priority?: Priority;
  estimate_min?: number;
  assignee?: string;
  tags?: string[];
  due?: string;
}

export interface PlanInput {
  goal: string;
  description?: string;
  project?: string;
  priority?: Priority;
  due?: string;
  tags?: string[];
  assignee?: string;
  steps: PlanStep[];
}

export interface PlanResult {
  goal: Task;
  steps: Task[];
}

export type ProposalKind = "change" | "review";
export type ProposalStatus = "pending" | "approved" | "rejected";

export interface Proposal {
  id: number;
  kind: ProposalKind;
  actor: string;
  task_ref: string | null;
  method: string;
  params: Record<string, unknown>;
  summary: string;
  status: ProposalStatus;
  note: string | null;
  result: unknown;
  created_at: string;
  decided_at: string | null;
  decided_by: string | null;
}

export type RunPurpose = "work" | "plan";
export type RunStatus = "running" | "succeeded" | "failed" | "cancelled" | "interrupted";

export interface Run {
  id: number;
  task_ref: string;
  task_title: string;
  agent: string;
  purpose: RunPurpose;
  command: string;
  cwd: string;
  worktree: string | null;
  branch: string | null;
  pid: number | null;
  status: RunStatus;
  exit_code: number | null;
  error: string | null;
  log_path: string;
  started_at: string;
  ended_at: string | null;
}

export interface VoiceConfig {
  enabled: boolean;
  base_url: string;
  transcribe_model: string;
  chat_model: string;
  language: string;
  speak_replies: boolean;
  tts_engine: "system" | "openai";
  tts_voice: string;
  tts_model: string;
  tts_rate: number;
  tts_volume: number;
  ptt_key: string;
  global_shortcut: string;
}

export const DEFAULT_VOICE_CONFIG: VoiceConfig = {
  enabled: false,
  base_url: "https://api.openai.com/v1",
  transcribe_model: "whisper-1",
  chat_model: "gpt-4o-mini",
  language: "",
  speak_replies: true,
  tts_engine: "system",
  tts_voice: "",
  tts_model: "gpt-4o-mini-tts",
  tts_rate: 1,
  tts_volume: 1,
  ptt_key: "ctrl+space",
  global_shortcut: "CommandOrControl+Shift+F9",
};

export interface VoiceAction {
  tool: string;
  summary: string;
  ok: boolean;
}

export interface VoiceUiAction {
  kind: "navigate" | "open_task" | "set_theme" | "track_plan" | "open_day_plan";
  value: string | { task: string; run: number };
}

export type VoiceOutcome =
  | { status: "reply"; text: string; actions: VoiceAction[]; ui: VoiceUiAction[] }
  | { status: "confirm"; pending: { tool: string; method: string; params: Record<string, unknown>; summary: string }; actions: VoiceAction[]; ui: VoiceUiAction[] };

export interface VoiceCommandResult {
  transcript: string;
  outcome: VoiceOutcome | null;
}

export interface RepoDoc {
  path: string;
  excerpt: string;
  truncated: boolean;
}

/** What Tudoli can read from the project's repository folder (`get_repo_context`). */
export interface RepoContext {
  root: string;
  is_git: boolean;
  branch: string | null;
  recent_commits: string[];
  changes: string[];
  file_count: number;
  files: string[];
  files_truncated: boolean;
  languages: [string, number][];
  docs: RepoDoc[];
}

export interface PlanStarted {
  task: Task;
  run: Run;
}

export interface ProjectTemplate {
  id: string;
  name: string;
  description: string;
  icon: string;
  color: string;
  repo: boolean;
  statuses: string[];
  fields: string[];
  starters: string[];
}

export type Cadence = "daily" | "days" | "weekly";

export interface HabitDay {
  day: string;
  done: boolean;
  scheduled: boolean;
}

export interface Habit {
  id: number;
  name: string;
  icon: string | null;
  color: string | null;
  project: string | null;
  cadence: Cadence;
  days: string[];
  target: number;
  start_date: string;
  archived: boolean;
  today: string;
  done_today: boolean;
  due_today: boolean;
  streak: number;
  best_streak: number;
  week_count: number;
  total: number;
  recent: HabitDay[];
}

export interface DayBlock {
  ref: string;
  title: string;
  priority: Priority;
  project_key: string;
  estimate_min: number | null;
  start: string;
  end: string;
  reason: string;
}

export interface DayLeftover {
  ref: string;
  title: string;
  priority: Priority;
  estimate_min: number | null;
  reason: string;
}

export interface DayPlan {
  date: string;
  day_start: string;
  day_end: string;
  blocks: DayBlock[];
  fixed: DayBlock[];
  leftovers: DayLeftover[];
  habits_due: { id: number; name: string; streak: number }[];
  overdue: number;
  planned_min: number;
  fixed_min: number;
  free_min: number;
}

/** A task linked to an item in an external tool (models.rs `ExternalLink`). */
export interface ExternalLink {
  system: string;
  external_id: string;
  task_id: number;
  task_ref: string;
  url: string | null;
  /** `status|version|verdict`, e.g. `in_review|2|pending`. */
  state: string;
  title: string | null;
  synced_at: string;
}

export interface ProofroomSyncResult {
  linked: string[];
  changes: string[];
  unknown_refs: string[];
  reports: string[];
  cursor: string | null;
}

export interface ProofroomConfig {
  enabled: boolean;
  url: string;
  interval_min: number;
}

export interface ProofroomStatus {
  config: ProofroomConfig;
  has_token: boolean;
  last_sync: { at: string; changes: number; linked: number; reports: number; unknown_refs: string[] } | null;
  cursor: string | null;
}
