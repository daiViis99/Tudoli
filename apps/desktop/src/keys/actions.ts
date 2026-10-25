// Every command in the app lives here once; the command palette, keyboard shortcuts and
// the keybinding editor all read from this registry.

import { call } from "../api/client";
import type { Priority, Task, ViewLayout } from "../api/types";
import { queryClient } from "../lib/queryClient";
import { usePrefs } from "../store/prefs";
import { toast } from "../store/toast";
import { useVoice } from "../store/voice";
import { navKey, useUi, type Nav } from "../store/ui";

export interface Action {
  id: string;
  title: string;
  section: "General" | "Navigation" | "Task" | "View";
  keys: string[];
  /** Only runs (and shows in the palette) when this returns true. */
  enabled?: () => boolean;
  run: () => void | Promise<void>;
  /** Keep working while typing in an input (for mod+ combos). */
  global?: boolean;
}

const ui = () => useUi.getState();
const hasSelection = () => !!useUi.getState().selected;

async function mutate(method: string, params: object, success?: string) {
  try {
    await call(method, params);
    if (success) toast(success, "success");
  } catch (e) {
    toast((e as Error).message, "error");
  } finally {
    await queryClient.invalidateQueries({ queryKey: ["tudoli"] });
  }
}

async function selectedTask(): Promise<Task | null> {
  const ref = ui().selected;
  if (!ref) return null;
  return call<Task>("get_task", { ref });
}

const go = (nav: Nav) => () => ui().setNav(nav);

const setPriority = (priority: Priority) => async () => {
  const ref = ui().selected;
  if (ref) await mutate("update_task", { ref, priority });
};

const setLayout = (layout: ViewLayout) => () => {
  const s = ui();
  s.setLayout(navKey(s.nav), layout);
};

export const ACTIONS: Action[] = [
  // General
  { id: "palette.open", title: "Command palette", section: "General", keys: ["mod+k"], global: true, run: () => ui().setPalette(true) },
  { id: "task.new", title: "New task", section: "General", keys: ["n", "c"], run: () => ui().focusQuickAdd() },
  { id: "search.focus", title: "Search tasks", section: "General", keys: ["/"], run: () => ui().focusSearch() },
  { id: "settings.open", title: "Open settings", section: "General", keys: ["mod+,"], global: true, run: () => ui().openSettings() },
  { id: "shortcuts.show", title: "Keyboard shortcuts", section: "General", keys: ["?"], run: () => ui().openSettings("keybindings") },
  { id: "sidebar.toggle", title: "Toggle sidebar", section: "General", keys: ["mod+\\"], global: true, run: () => ui().toggleSidebar() },
  {
    id: "theme.toggle",
    title: "Toggle light / dark",
    section: "General",
    keys: ["mod+shift+l"],
    global: true,
    run: () => {
      const dark = document.documentElement.classList.contains("dark");
      usePrefs.getState().setAppearance({ mode: dark ? "light" : "dark" });
    },
  },
  {
    id: "voice.toggle",
    title: "Voice control: start / stop listening",
    section: "General",
    keys: ["mod+shift+v"],
    global: true,
    enabled: () => useVoice.getState().config.enabled,
    run: () => void useVoice.getState().toggle(),
  },
  { id: "plan.day", title: "Plan my day…", section: "Task", keys: [], run: () => ui().openDayPlan("today") },
  { id: "plan.ai", title: "Plan a goal with an agent…", section: "Task", keys: [], run: () => ui().setPlanOpen(true) },
  { id: "completed.toggle", title: "Show / hide completed", section: "View", keys: ["shift+h"], run: () => ui().toggleCompleted() },

  // Navigation
  { id: "nav.inbox", title: "Go to Inbox", section: "Navigation", keys: ["g i"], run: go({ kind: "inbox" }) },
  { id: "nav.today", title: "Go to Today", section: "Navigation", keys: ["g t"], run: go({ kind: "today" }) },
  { id: "nav.upcoming", title: "Go to Upcoming", section: "Navigation", keys: ["g u"], run: go({ kind: "upcoming" }) },
  { id: "nav.all", title: "Go to All tasks", section: "Navigation", keys: ["g e"], run: go({ kind: "all" }) },
  { id: "nav.queue", title: "Go to Agent queue", section: "Navigation", keys: ["g a"], run: go({ kind: "queue" }) },
  { id: "nav.calendar", title: "Go to Calendar", section: "Navigation", keys: ["g c"], run: go({ kind: "calendar" }) },
  { id: "nav.habits", title: "Go to Habits", section: "Navigation", keys: ["g h"], run: go({ kind: "habits" }) },
  { id: "nav.runs", title: "Go to Agent runs", section: "Navigation", keys: ["g x"], run: go({ kind: "runs" }) },
  { id: "nav.review", title: "Go to Review inbox", section: "Navigation", keys: ["g r"], run: go({ kind: "review" }) },
  { id: "nav.activity", title: "Go to Activity", section: "Navigation", keys: ["g l"], run: go({ kind: "activity" }) },
  { id: "list.next", title: "Next task", section: "Navigation", keys: ["j", "down"], run: () => ui().moveSelection(1) },
  { id: "list.prev", title: "Previous task", section: "Navigation", keys: ["k", "up"], run: () => ui().moveSelection(-1) },
  { id: "task.close", title: "Close task panel", section: "Navigation", keys: ["escape"], enabled: hasSelection, run: () => ui().select(null) },

  // View
  { id: "layout.list", title: "Show as list", section: "View", keys: ["v l"], run: setLayout("list") },
  { id: "layout.kanban", title: "Show as board", section: "View", keys: ["v b"], run: setLayout("kanban") },
  { id: "layout.calendar", title: "Show as calendar", section: "View", keys: ["v c"], run: setLayout("calendar") },

  // Task
  { id: "task.edit", title: "Edit title", section: "Task", keys: ["e"], enabled: hasSelection, run: () => ui().focusTitle() },
  {
    id: "task.toggleDone",
    title: "Complete / reopen",
    section: "Task",
    keys: ["x"],
    enabled: hasSelection,
    run: async () => {
      const t = await selectedTask();
      if (!t) return;
      const closed = t.category === "done" || t.category === "cancelled";
      await mutate(closed ? "reopen_task" : "complete_task", { ref: t.ref });
    },
  },
  {
    id: "task.dueToday",
    title: "Due today",
    section: "Task",
    keys: ["t"],
    enabled: hasSelection,
    run: async () => mutate("update_task", { ref: ui().selected, due: "today" }),
  },
  {
    id: "task.dueTomorrow",
    title: "Due tomorrow",
    section: "Task",
    keys: ["shift+t"],
    enabled: hasSelection,
    run: async () => mutate("update_task", { ref: ui().selected, due: "tomorrow" }),
  },
  {
    id: "task.assignAgent",
    title: "Hand to agents / take back",
    section: "Task",
    keys: ["a"],
    enabled: hasSelection,
    run: async () => {
      const t = await selectedTask();
      if (!t) return;
      const toAgents = !t.assignee?.startsWith("agent:");
      await mutate("update_task", { ref: t.ref, assignee: toAgents ? "agent:*" : "me" }, toAgents ? `${t.ref} queued for agents` : `${t.ref} assigned to you`);
    },
  },
  { id: "task.priority.urgent", title: "Priority: urgent", section: "Task", keys: ["1"], enabled: hasSelection, run: setPriority("urgent") },
  { id: "task.priority.high", title: "Priority: high", section: "Task", keys: ["2"], enabled: hasSelection, run: setPriority("high") },
  { id: "task.priority.medium", title: "Priority: medium", section: "Task", keys: ["3"], enabled: hasSelection, run: setPriority("medium") },
  { id: "task.priority.low", title: "Priority: low", section: "Task", keys: ["4"], enabled: hasSelection, run: setPriority("low") },
  { id: "task.priority.none", title: "Priority: none", section: "Task", keys: ["0"], enabled: hasSelection, run: setPriority("none") },
  {
    id: "task.delete",
    title: "Delete task",
    section: "Task",
    keys: ["mod+backspace", "delete"],
    enabled: hasSelection,
    run: async () => {
      const ref = ui().selected;
      if (!ref || !window.confirm(`Delete ${ref}? This cannot be undone.`)) return;
      ui().moveSelection(1);
      if (ui().selected === ref) ui().select(null);
      await mutate("delete_task", { ref }, `Deleted ${ref}`);
    },
  },
];

/** Effective key bindings: user overrides on top of defaults. */
export function effectiveBindings(overrides: Record<string, string[]>): Record<string, string[]> {
  const out: Record<string, string[]> = {};
  for (const a of ACTIONS) out[a.id] = overrides[a.id] ?? a.keys;
  return out;
}
