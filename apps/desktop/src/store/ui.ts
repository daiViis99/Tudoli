import { create } from "zustand";
import { persist, createJSONStorage } from "zustand/middleware";
import type { ViewLayout } from "../api/types";

export type Nav =
  | { kind: "inbox" }
  | { kind: "today" }
  | { kind: "upcoming" }
  | { kind: "all" }
  | { kind: "queue" }
  | { kind: "calendar" }
  | { kind: "activity" }
  | { kind: "review" }
  | { kind: "runs" }
  | { kind: "habits" }
  | { kind: "project"; key: string }
  | { kind: "tag"; name: string }
  | { kind: "view"; id: number };

export type GroupBy = "none" | "status" | "priority" | "project" | "due";

export type SettingsTab = "appearance" | "voice" | "keybindings" | "workflow" | "projects" | "agents" | "integrations" | "data";

export function navKey(nav: Nav): string {
  switch (nav.kind) {
    case "project":
      return `project:${nav.key}`;
    case "tag":
      return `tag:${nav.name}`;
    case "view":
      return `view:${nav.id}`;
    default:
      return nav.kind;
  }
}

interface UiState {
  nav: Nav;
  selected: string | null;
  visibleRefs: string[];
  sidebarCollapsed: boolean;
  paletteOpen: boolean;
  settingsOpen: boolean;
  settingsTab: SettingsTab;
  /** Date being planned in the day-plan dialog (`today`, `tomorrow`, YYYY-MM-DD), null = closed. */
  dayPlan: string | null;
  openDayPlan: (date?: string) => void;
  closeDayPlan: () => void;
  newProjectOpen: boolean;
  setNewProjectOpen: (open: boolean) => void;
  planOpen: boolean;
  setPlanOpen: (open: boolean) => void;
  quickAddFocus: number;
  searchFocus: number;
  titleFocus: number;
  search: string;
  showCompleted: boolean;
  layouts: Record<string, ViewLayout>;
  groups: Record<string, GroupBy>;
  calendarMode: "week" | "month";
  calendarAnchor: string;
  setNav: (nav: Nav) => void;
  select: (ref: string | null) => void;
  setVisible: (refs: string[]) => void;
  toggleSidebar: () => void;
  setPalette: (open: boolean) => void;
  openSettings: (tab?: SettingsTab) => void;
  closeSettings: () => void;
  focusQuickAdd: () => void;
  focusSearch: () => void;
  focusTitle: () => void;
  setSearch: (q: string) => void;
  toggleCompleted: () => void;
  setLayout: (key: string, layout: ViewLayout) => void;
  setGroup: (key: string, group: GroupBy) => void;
  setCalendar: (p: { mode?: "week" | "month"; anchor?: string }) => void;
  moveSelection: (delta: number) => void;
}

const safeStorage = createJSONStorage(() => {
  try {
    return window.localStorage;
  } catch {
    const mem = new Map<string, string>();
    return {
      getItem: (k: string) => mem.get(k) ?? null,
      setItem: (k: string, v: string) => void mem.set(k, v),
      removeItem: (k: string) => void mem.delete(k),
    };
  }
});

export const useUi = create<UiState>()(
  persist(
    (set, get) => ({
      nav: { kind: "inbox" },
      selected: null,
      visibleRefs: [],
      sidebarCollapsed: false,
      paletteOpen: false,
      settingsOpen: false,
      settingsTab: "appearance",
      dayPlan: null,
      openDayPlan: (date = "today") => set({ dayPlan: date }),
      closeDayPlan: () => set({ dayPlan: null }),
      newProjectOpen: false,
      setNewProjectOpen: (newProjectOpen) => set({ newProjectOpen }),
      planOpen: false,
      setPlanOpen: (planOpen) => set({ planOpen }),
      quickAddFocus: 0,
      searchFocus: 0,
      titleFocus: 0,
      search: "",
      showCompleted: false,
      layouts: {},
      groups: {},
      calendarMode: "week",
      calendarAnchor: new Date().toISOString(),
      setNav: (nav) => set({ nav, search: "" }),
      select: (selected) => set({ selected }),
      setVisible: (visibleRefs) => {
        const cur = get().visibleRefs;
        if (cur.length === visibleRefs.length && cur.every((r, i) => r === visibleRefs[i])) return;
        set({ visibleRefs });
      },
      toggleSidebar: () => set((s) => ({ sidebarCollapsed: !s.sidebarCollapsed })),
      setPalette: (paletteOpen) => set({ paletteOpen }),
      openSettings: (tab) => set((s) => ({ settingsOpen: true, settingsTab: tab ?? s.settingsTab })),
      closeSettings: () => set({ settingsOpen: false }),
      focusQuickAdd: () => set((s) => ({ quickAddFocus: s.quickAddFocus + 1 })),
      focusSearch: () => set((s) => ({ searchFocus: s.searchFocus + 1 })),
      focusTitle: () => set((s) => ({ titleFocus: s.titleFocus + 1 })),
      setSearch: (search) => set({ search }),
      toggleCompleted: () => set((s) => ({ showCompleted: !s.showCompleted })),
      setLayout: (key, layout) => set((s) => ({ layouts: { ...s.layouts, [key]: layout } })),
      setGroup: (key, group) => set((s) => ({ groups: { ...s.groups, [key]: group } })),
      setCalendar: ({ mode, anchor }) =>
        set((s) => ({ calendarMode: mode ?? s.calendarMode, calendarAnchor: anchor ?? s.calendarAnchor })),
      moveSelection: (delta) => {
        const { visibleRefs, selected } = get();
        if (!visibleRefs.length) return;
        const idx = selected ? visibleRefs.indexOf(selected) : -1;
        const next = idx === -1 ? (delta > 0 ? 0 : visibleRefs.length - 1) : Math.min(Math.max(idx + delta, 0), visibleRefs.length - 1);
        set({ selected: visibleRefs[next] });
      },
    }),
    {
      name: "tudoli.ui",
      storage: safeStorage,
      partialize: (s) => ({
        nav: s.nav,
        sidebarCollapsed: s.sidebarCollapsed,
        showCompleted: s.showCompleted,
        layouts: s.layouts,
        groups: s.groups,
        calendarMode: s.calendarMode,
      }),
    },
  ),
);
