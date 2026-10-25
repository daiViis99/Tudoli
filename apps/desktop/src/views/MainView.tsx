import { HabitsView, HabitStrip } from "./HabitsView";
import { ProjectIcon } from "../lib/projectIcon";
import { useEffect, useMemo, useRef, type ReactNode } from "react";
import {
  Activity,
  Bot,
  CalendarDays,
  CalendarRange,
  Columns3,
  Eye,
  EyeOff,
  Hash,
  Inbox,
  Layers,
  List,
  ListTodo,
  Play,
  Repeat,
  Save,
  ShieldCheck,
  Search,
  Star,
  Trash2,
} from "lucide-react";
import { call } from "../api/client";
import { invalidateAll, useProjects, useStatuses, useTasks, useViews } from "../api/hooks";
import type { SavedView, TaskFilter, ViewLayout } from "../api/types";
import { QuickAdd } from "../components/QuickAdd";
import { Empty, IconButton, Select } from "../components/ui";
import { toast } from "../store/toast";
import { navKey, useUi, type GroupBy, type Nav } from "../store/ui";
import { queryClient } from "../lib/queryClient";
import { cn, errorMessage } from "../lib/format";
import { isMac, isTypingTarget } from "../keys/keymap";
import { isTauri } from "../api/client";
import { ListView } from "./ListView";
import { KanbanView } from "./KanbanView";
import { CalendarView } from "./CalendarView";
import { ActivityView, AgentQueueView, UpcomingView } from "./AgentViews";
import { ReviewInboxView } from "./ReviewInbox";
import { VoiceButton } from "../components/VoicePanel";
import { RunsView } from "./RunsView";

interface Spec {
  title: string;
  subtitle?: string;
  icon: ReactNode;
  filter: TaskFilter;
  layouts: ViewLayout[];
  defaultLayout: ViewLayout;
  defaultGroup: GroupBy;
  quickAdd?: { project?: string; tags?: string[]; assignee?: string; due?: string };
  project?: string;
  special?: "upcoming" | "queue" | "activity" | "review" | "runs" | "habits";
  showHabits?: boolean;
  showProject?: boolean;
  view?: SavedView;
}

const ALL: ViewLayout[] = ["list", "kanban", "calendar"];

function useSpec(nav: Nav): Spec | null {
  const { data: projects = [] } = useProjects(true);
  const { data: views = [] } = useViews();
  switch (nav.kind) {
    case "inbox":
      return { title: "Inbox", icon: <Inbox size={18} />, filter: { project: "INBOX" }, layouts: ALL, defaultLayout: "list", defaultGroup: "none", quickAdd: { project: "INBOX" }, project: "INBOX" };
    case "today":
      return { title: "Today", subtitle: "Due today and overdue", icon: <Star size={18} />, filter: { due_before: "today", sort: "due" }, layouts: ["list", "kanban"], defaultLayout: "list", defaultGroup: "none", quickAdd: { due: "today" }, showProject: true, showHabits: true };
    case "upcoming":
      return { title: "Upcoming", subtitle: "Next 14 days", icon: <CalendarRange size={18} />, filter: {}, layouts: ["list"], defaultLayout: "list", defaultGroup: "due", special: "upcoming", showProject: true };
    case "all":
      return { title: "All tasks", icon: <ListTodo size={18} />, filter: {}, layouts: ALL, defaultLayout: "list", defaultGroup: "project", showProject: true };
    case "calendar":
      return { title: "Calendar", icon: <CalendarDays size={18} />, filter: {}, layouts: ["calendar"], defaultLayout: "calendar", defaultGroup: "none", showProject: true };
    case "queue":
      return { title: "Agent queue", subtitle: "Work handed to AI agents", icon: <Bot size={18} className="text-agent" />, filter: {}, layouts: ["list"], defaultLayout: "list", defaultGroup: "none", special: "queue", quickAdd: { assignee: "agent:*" } };
    case "habits":
      return { title: "Habits", subtitle: "Routines and streaks", icon: <Repeat size={18} className="text-success" />, filter: {}, layouts: ["list"], defaultLayout: "list", defaultGroup: "none", special: "habits" };
    case "runs":
      return { title: "Agent runs", subtitle: "Agents Tudoli started on your tasks", icon: <Play size={18} className="text-info" />, filter: {}, layouts: ["list"], defaultLayout: "list", defaultGroup: "none", special: "runs" };
    case "review":
      return { title: "Review inbox", subtitle: "What your agents proposed or finished", icon: <ShieldCheck size={18} className="text-warning" />, filter: {}, layouts: ["list"], defaultLayout: "list", defaultGroup: "none", special: "review" };
    case "activity":
      return { title: "Activity", subtitle: "Everything you and your agents changed", icon: <Activity size={18} />, filter: {}, layouts: ["list"], defaultLayout: "list", defaultGroup: "none", special: "activity" };
    case "project": {
      const p = projects.find((x) => x.key === nav.key);
      if (!p) return null;
      return {
        title: p.name,
        subtitle: p.repo_path ?? p.description ?? undefined,
        icon: <ProjectIcon project={p} size={18} />,
        filter: { project: p.key },
        layouts: ALL,
        defaultLayout: "list",
        defaultGroup: "none",
        quickAdd: { project: p.key },
        project: p.key,
      };
    }
    case "tag":
      return { title: `#${nav.name}`, icon: <Hash size={18} />, filter: { tags: [nav.name] }, layouts: ALL, defaultLayout: "list", defaultGroup: "project", quickAdd: { tags: [nav.name] }, showProject: true };
    case "view": {
      const v = views.find((x) => x.id === nav.id);
      if (!v) return null;
      return {
        title: v.name,
        icon: <Layers size={18} />,
        filter: v.filter,
        layouts: ALL,
        defaultLayout: v.layout,
        defaultGroup: (v.group_by as GroupBy) ?? "none",
        quickAdd: { project: v.filter.project ?? undefined, tags: v.filter.tags },
        project: v.filter.project ?? undefined,
        showProject: !v.filter.project,
        view: v,
      };
    }
  }
}

const LAYOUT_ICON: Record<ViewLayout, ReactNode> = {
  list: <List size={15} />,
  kanban: <Columns3 size={15} />,
  calendar: <CalendarDays size={15} />,
};

export function MainView() {
  const nav = useUi((s) => s.nav);
  const setNav = useUi((s) => s.setNav);
  const key = navKey(nav);
  const spec = useSpec(nav);
  const layoutPref = useUi((s) => s.layouts[key]);
  const groupPref = useUi((s) => s.groups[key]);
  const setLayout = useUi((s) => s.setLayout);
  const setGroup = useUi((s) => s.setGroup);
  const search = useUi((s) => s.search);
  const setSearch = useUi((s) => s.setSearch);
  const showCompleted = useUi((s) => s.showCompleted);
  const toggleCompleted = useUi((s) => s.toggleCompleted);
  const searchFocus = useUi((s) => s.searchFocus);
  const searchRef = useRef<HTMLInputElement>(null);

  const layout: ViewLayout = spec && layoutPref && spec.layouts.includes(layoutPref) ? layoutPref : (spec?.defaultLayout ?? "list");
  const groupBy: GroupBy = groupPref ?? spec?.defaultGroup ?? "none";

  const filter = useMemo<TaskFilter>(() => {
    const f: TaskFilter = { ...(spec?.filter ?? {}) };
    if (search.trim()) f.search = search.trim();
    if (showCompleted || layout === "kanban") f.include_closed = true;
    if (layout === "calendar") f.include_closed = showCompleted;
    return f;
  }, [spec, search, showCompleted, layout]);

  const { data: tasks = [], isLoading, error } = useTasks(filter, !!spec && !spec.special);
  const { data: statuses = [] } = useStatuses(spec?.project);

  useEffect(() => {
    if (searchFocus) searchRef.current?.focus();
  }, [searchFocus]);

  // Unknown project/view (deleted elsewhere) → back to the inbox.
  const { isFetched: projectsLoaded } = useProjects(true);
  useEffect(() => {
    if (!spec && projectsLoaded) setNav({ kind: "inbox" });
  }, [spec, projectsLoaded, setNav]);

  if (!spec) return null;

  const saveView = async () => {
    const name = window.prompt("Name for this view", spec.view?.name ?? (search ? `“${search}”` : `${spec.title} view`));
    if (!name) return;
    try {
      const v = await call<SavedView>("save_view", {
        id: spec.view?.id,
        name,
        layout,
        group_by: groupBy,
        filter: { ...spec.filter, ...(search.trim() ? { search: search.trim() } : {}) },
      });
      await invalidateAll(queryClient);
      setNav({ kind: "view", id: v.id });
      toast(`Saved view “${v.name}”`, "success");
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  const deleteView = async () => {
    if (!spec.view || !window.confirm(`Delete view “${spec.view.name}”?`)) return;
    await call("delete_view", { id: spec.view.id });
    await invalidateAll(queryClient);
    setNav({ kind: "inbox" });
  };

  const open = tasks.filter((t) => t.category === "todo" || t.category === "in_progress").length;

  return (
    <div className="flex h-full min-w-0 flex-1 flex-col">
      <header className={cn("drag-region flex h-12 shrink-0 items-center gap-3 border-b border-border px-4", isTauri && isMac && "pt-0")} data-tauri-drag-region>
        <span className="flex items-center text-muted">{spec.icon}</span>
        <div className="flex min-w-0 items-baseline gap-2" data-tauri-drag-region>
          <h1 className="max-w-[260px] shrink-0 truncate text-[15px] font-semibold tracking-tight">{spec.title}</h1>
          {!spec.special && <span className="text-[12px] tabular-nums text-muted">{open}</span>}
          {spec.subtitle && <span className="hidden truncate text-[12px] text-muted/80 lg:inline">{spec.subtitle}</span>}
        </div>
        <div className="no-drag ml-auto flex items-center gap-1">
          <VoiceButton />
          {!spec.special && (
            <label className="relative mr-1 flex items-center">
              <Search size={14} className="pointer-events-none absolute left-2 text-muted" />
              <input
                ref={searchRef}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    setSearch("");
                    (e.target as HTMLInputElement).blur();
                  }
                }}
                placeholder="Search"
                aria-label="Search tasks"
                className="h-7 w-[160px] rounded-ui-sm border border-transparent bg-surface-2 pr-2 pl-7 text-[12.5px] outline-none transition-all placeholder:text-muted focus:w-[220px] focus:border-accent/50 focus:bg-surface"
              />
            </label>
          )}
          {layout === "list" && !spec.special && (
            <Select<GroupBy>
              ariaLabel="Group by"
              value={groupBy}
              onChange={(g) => setGroup(key, g)}
              className="h-7 text-[12px]"
              options={[
                { value: "none", label: "No grouping" },
                { value: "status", label: "By status" },
                { value: "priority", label: "By priority" },
                { value: "project", label: "By project" },
                { value: "due", label: "By due date" },
              ]}
            />
          )}
          {!spec.special && (
            <IconButton label={showCompleted ? "Hide completed" : "Show completed"} active={showCompleted} onClick={toggleCompleted}>
              {showCompleted ? <Eye size={15} /> : <EyeOff size={15} />}
            </IconButton>
          )}
          {!spec.special && nav.kind !== "calendar" && (
            <IconButton label={spec.view ? "Update view" : "Save as view"} onClick={saveView}>
              <Save size={15} />
            </IconButton>
          )}
          {spec.view && (
            <IconButton label="Delete view" onClick={deleteView}>
              <Trash2 size={15} />
            </IconButton>
          )}
          {spec.layouts.length > 1 && (
            <div className="ml-1 flex rounded-ui-sm bg-surface-2 p-0.5" role="tablist" aria-label="Layout">
              {spec.layouts.map((l) => (
                <button
                  key={l}
                  type="button"
                  role="tab"
                  aria-selected={layout === l}
                  title={`${l[0].toUpperCase()}${l.slice(1)} layout`}
                  onClick={() => setLayout(key, l)}
                  className={cn("flex h-6 w-7 items-center justify-center rounded-[calc(var(--radius)*0.5)]", layout === l ? "bg-surface text-fg shadow-sm" : "text-muted hover:text-fg")}
                >
                  {LAYOUT_ICON[l]}
                </button>
              ))}
            </div>
          )}
        </div>
      </header>

      {spec.special !== "activity" && spec.special !== "review" && spec.special !== "runs" && spec.special !== "habits" && <QuickAdd defaults={spec.quickAdd ?? {}} />}

      <div
        className={cn("min-h-0 flex-1", layout === "list" || spec.special ? "overflow-y-auto" : "overflow-hidden")}
        onMouseDown={(e) => {
          // Clicking empty space clears the selection.
          if (e.target === e.currentTarget && !isTypingTarget(document.activeElement)) useUi.getState().select(null);
        }}
      >
        {error && <Empty title="Could not load tasks" hint={errorMessage(error)} />}
        {spec.special === "queue" && <AgentQueueView />}
        {spec.special === "activity" && <ActivityView />}
        {spec.special === "review" && <ReviewInboxView />}
        {spec.special === "runs" && <RunsView />}
        {spec.special === "habits" && <HabitsView />}
        {spec.showHabits && <HabitStrip />}
        {spec.special === "upcoming" && <UpcomingView project={spec.project} />}
        {!spec.special && !error && (
          <>
            {layout === "list" &&
              (tasks.length === 0 && !isLoading ? (
                <Empty
                  icon={<ListTodo size={36} />}
                  title={search ? "No matching tasks" : "All clear"}
                  hint={search ? "Try a different search." : "Add a task above — or let an agent add some with `tudoli add`."}
                />
              ) : (
                <ListView tasks={tasks} statuses={statuses} groupBy={groupBy} showProject={spec.showProject} />
              ))}
            {layout === "kanban" && <KanbanView tasks={tasks} statuses={statuses} project={spec.project} showClosed={showCompleted} />}
            {layout === "calendar" && <CalendarView tasks={tasks} />}
          </>
        )}
      </div>
    </div>
  );
}
