import { describe, expect, it } from "vitest";
import { describeRecurrence, isOverdue, agentName, actorLabel } from "./format";
import { canonicalChord, chordFromEvent, comboLabel, findConflicts, normalizeCombo } from "../keys/keymap";
import { BUILTIN_THEMES, DEFAULT_APPEARANCE, activeTheme, parseTheme } from "../theme/themes";
import { groupTasks } from "../views/ListView";
import type { Task } from "../api/types";

const task = (over: Partial<Task>): Task => ({
  id: 1,
  ref: "WEB-1",
  project_id: 1,
  project_key: "WEB",
  number: 1,
  title: "t",
  description: "",
  status_id: 2,
  status: "Todo",
  category: "todo",
  priority: "none",
  parent_id: null,
  due_at: null,
  due_all_day: false,
  scheduled_start: null,
  scheduled_end: null,
  estimate_min: null,
  assignee: null,
  claimed_by: null,
  claimed_at: null,
  recurrence: null,
  links: [],
  tags: [],
  fields: {},
  blocked_by: [],
  blocked: false,
  position: 1,
  subtasks_total: 0,
  subtasks_done: 0,
  created_by: "user",
  updated_by: "user",
  created_at: "2026-10-01T10:00:00Z",
  updated_at: "2026-10-01T10:00:00Z",
  completed_at: null,
  ...over,
});

describe("format", () => {
  it("describes recurrence rules like the core", () => {
    expect(describeRecurrence("FREQ=DAILY")).toBe("Every day");
    expect(describeRecurrence("FREQ=WEEKLY;INTERVAL=2")).toBe("Every 2 weeks");
    expect(describeRecurrence("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR")).toBe("Every weekday");
    expect(describeRecurrence("FREQ=WEEKLY;BYDAY=MO,TH")).toBe("Every Mon, Thu");
  });

  it("detects overdue tasks", () => {
    const now = new Date("2026-10-06T12:00:00");
    expect(isOverdue(task({ due_at: "2026-10-05T00:00:00", due_all_day: true }), now)).toBe(true);
    expect(isOverdue(task({ due_at: new Date("2026-10-06T00:00:00").toISOString(), due_all_day: true }), now)).toBe(false);
    expect(isOverdue(task({ due_at: new Date("2026-10-06T09:00:00").toISOString() }), now)).toBe(true);
    expect(isOverdue(task({ due_at: "2026-10-01T00:00:00Z", category: "done" }), now)).toBe(false);
  });

  it("labels actors", () => {
    expect(agentName("agent:claude")).toBe("claude");
    expect(agentName("agent:*")).toBe("any agent");
    expect(agentName("user")).toBeNull();
    expect(actorLabel("user")).toBe("You");
  });
});

describe("keymap", () => {
  it("normalizes combos", () => {
    expect(normalizeCombo("Shift+Mod+K")).toBe("mod+shift+k");
    expect(normalizeCombo("g  i")).toBe("g i");
    expect(normalizeCombo("ArrowDown")).toBe("down");
  });

  it("reads chords from events", () => {
    expect(chordFromEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }))).toBe("mod+k");
    expect(chordFromEvent(new KeyboardEvent("keydown", { key: "?", shiftKey: true }))).toBe("?");
    expect(chordFromEvent(new KeyboardEvent("keydown", { key: "T", shiftKey: true }))).toBe("shift+t");
    expect(chordFromEvent(new KeyboardEvent("keydown", { key: "Shift", shiftKey: true }))).toBeNull();
  });

  it("finds conflicts and prefix clashes", () => {
    const c = findConflicts({ a: ["x"], b: ["X"], c: ["g"], d: ["g i"] });
    expect(c.get("x")).toEqual(["a", "b"]);
    expect(c.get("g")).toContain("d");
    expect(comboLabel("g i")).toEqual([["G"], ["I"]]);
  });
});

describe("themes", () => {
  it("picks the theme for the mode", () => {
    expect(activeTheme({ ...DEFAULT_APPEARANCE, mode: "dark" }).dark).toBe(true);
    expect(activeTheme({ ...DEFAULT_APPEARANCE, mode: "system" }, false).id).toBe("tudoli-light");
  });

  it("validates imported themes", () => {
    const t = parseTheme(JSON.stringify({ name: "Mine", dark: true, colors: { accent: "#ff0000", bg: "not-a-color" } }));
    expect(t.colors.accent).toBe("#ff0000");
    expect(t.colors.bg).toBe(BUILTIN_THEMES[1].colors.bg);
    expect(() => parseTheme("{}")).toThrow();
  });
});

describe("grouping", () => {
  it("groups by priority in order", () => {
    const groups = groupTasks(
      [task({ id: 1, priority: "low" }), task({ id: 2, priority: "urgent" }), task({ id: 3, priority: "low" })],
      "priority",
      [],
    );
    expect(groups.map((g) => g.label)).toEqual(["Urgent", "Low"]);
    expect(groups[1].tasks).toHaveLength(2);
  });
});

describe("canonicalChord", () => {
  it("maps the primary modifier to mod and keeps order stable", () => {
    expect(canonicalChord("Shift+Ctrl+Space")).toBe("mod+shift+space");
    expect(canonicalChord("alt+v")).toBe("alt+v");
    expect(canonicalChord("ctrl+space")).toBe(chordFromEvent(new KeyboardEvent("keydown", { key: " ", ctrlKey: true })));
  });
});
