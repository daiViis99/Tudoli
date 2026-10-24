import { useState, type ReactNode } from "react";
import {
  Activity,
  Bot,
  CalendarDays,
  ChevronDown,
  ChevronRight,
  FolderGit2,
  Hash,
  Inbox,
  Play,
  ShieldCheck,
  Layers,
  ListTodo,
  Moon,
  Plus,
  Settings,
  Star,
  Sun,
  CalendarRange,
} from "lucide-react";
import { call } from "../api/client";
import { useProjects, useProposals, useRuns, useTags, useTasks, useViews } from "../api/hooks";
import { isTauri } from "../api/client";
import { usePrefs } from "../store/prefs";
import { toast } from "../store/toast";
import { navKey, useUi, type Nav } from "../store/ui";
import { cn, errorMessage } from "../lib/format";
import { activeTheme } from "../theme/themes";
import { queryClient } from "../lib/queryClient";
import { isMac } from "../keys/keymap";
import { IconButton } from "./ui";

function Item({ nav, icon, label, count, accent }: { nav: Nav; icon: ReactNode; label: string; count?: number; accent?: string }) {
  const current = useUi((s) => navKey(s.nav) === navKey(nav));
  const setNav = useUi((s) => s.setNav);
  return (
    <button
      type="button"
      onClick={() => setNav(nav)}
      className={cn(
        "flex h-[30px] w-full items-center gap-2.5 rounded-ui-sm px-2 text-left text-[13px] transition-colors",
        current ? "bg-surface-2 font-medium text-fg" : "text-muted hover:bg-surface-2/60 hover:text-fg",
      )}
    >
      <span className="flex w-4 justify-center" style={{ color: accent }}>
        {icon}
      </span>
      <span className="flex-1 truncate">{label}</span>
      {!!count && <span className="text-[11px] tabular-nums text-muted">{count}</span>}
    </button>
  );
}

function Group({ title, children, action, defaultOpen = true }: { title: string; children: ReactNode; action?: ReactNode; defaultOpen?: boolean }) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <div className="mt-4">
      <div className="group flex items-center px-2 pb-1">
        <button type="button" onClick={() => setOpen(!open)} className="flex flex-1 items-center gap-1 text-[11px] font-semibold uppercase tracking-wider text-muted/80 hover:text-muted">
          {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
          {title}
        </button>
        <span className="opacity-0 transition-opacity group-hover:opacity-100">{action}</span>
      </div>
      {open && <div className="space-y-px">{children}</div>}
    </div>
  );
}

export function Sidebar() {
  const { data: projects = [] } = useProjects();
  const { data: tags = [] } = useTags();
  const { data: views = [] } = useViews();
  const { data: today = [] } = useTasks({ due_before: "today" });
  const { data: queue = [] } = useTasks({ assignee: "agent:*", blocked: false });
  const { data: pendingReviews = [] } = useProposals("pending");
  const { data: runs = [] } = useRuns();
  const runningRuns = runs.filter((r) => r.status === "running").length;
  const setNav = useUi((s) => s.setNav);
  const openSettings = useUi((s) => s.openSettings);
  const appearance = usePrefs((s) => s.appearance);
  const setAppearance = usePrefs((s) => s.setAppearance);
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");

  const inbox = projects.find((p) => p.key === "INBOX");
  const others = projects.filter((p) => p.key !== "INBOX");
  const dark = activeTheme(appearance).dark;

  const createProject = async () => {
    const n = name.trim();
    setCreating(false);
    setName("");
    if (!n) return;
    try {
      const p = await call<{ key: string }>("create_project", { name: n });
      await queryClient.invalidateQueries({ queryKey: ["tudoli"] });
      setNav({ kind: "project", key: p.key });
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  return (
    <aside className="flex h-full w-[232px] shrink-0 flex-col border-r border-border bg-surface/60">
      <div className={cn("drag-region flex h-12 shrink-0 items-center gap-2 px-4", isTauri && isMac && "pl-[78px]")} data-tauri-drag-region>
        <img src="/tudoli.svg" alt="" className="h-5 w-5" draggable={false} />
        <span className="text-[14px] font-semibold tracking-tight">Tudoli</span>
      </div>
      <nav className="flex-1 overflow-y-auto px-2 pb-4" aria-label="Lists">
        <div className="space-y-px">
          <Item nav={{ kind: "inbox" }} icon={<Inbox size={15} />} label="Inbox" count={inbox?.open_tasks} />
          <Item nav={{ kind: "today" }} icon={<Star size={15} />} label="Today" count={today.length} />
          <Item nav={{ kind: "upcoming" }} icon={<CalendarRange size={15} />} label="Upcoming" />
          <Item nav={{ kind: "calendar" }} icon={<CalendarDays size={15} />} label="Calendar" />
          <Item nav={{ kind: "all" }} icon={<ListTodo size={15} />} label="All tasks" />
        </div>
        <div className="mt-3 space-y-px">
          <Item nav={{ kind: "queue" }} icon={<Bot size={15} />} label="Agent queue" count={queue.length} accent="var(--agent)" />
          <Item nav={{ kind: "runs" }} icon={<Play size={15} />} label="Agent runs" count={runningRuns} accent="var(--info)" />
          <Item nav={{ kind: "review" }} icon={<ShieldCheck size={15} />} label="Review inbox" count={pendingReviews.length} accent="var(--warning)" />
          <Item nav={{ kind: "activity" }} icon={<Activity size={15} />} label="Activity" />
        </div>

        <Group
          title="Projects"
          action={
            <IconButton label="New project" className="h-5 w-5" onClick={() => setCreating(true)}>
              <Plus size={13} />
            </IconButton>
          }
        >
          {others.map((p) => (
            <Item
              key={p.id}
              nav={{ kind: "project", key: p.key }}
              icon={p.repo_path ? <FolderGit2 size={15} /> : <span className="h-2.5 w-2.5 rounded-[3px]" style={{ background: p.color ?? "var(--muted)" }} />}
              accent={p.color ?? undefined}
              label={p.name}
              count={p.open_tasks}
            />
          ))}
          {creating ? (
            <input
              autoFocus
              value={name}
              onChange={(e) => setName(e.target.value)}
              onBlur={createProject}
              onKeyDown={(e) => {
                if (e.key === "Enter") void createProject();
                if (e.key === "Escape") {
                  setName("");
                  setCreating(false);
                }
              }}
              placeholder="Project name"
              className="h-[30px] w-full rounded-ui-sm border border-accent/50 bg-surface px-2 text-[13px] outline-none"
            />
          ) : (
            others.length === 0 && (
              <button type="button" onClick={() => setCreating(true)} className="w-full px-2 py-1 text-left text-[12px] text-muted hover:text-fg">
                + New project, or run <code className="font-mono">tudoli init</code> in a repo
              </button>
            )
          )}
        </Group>

        {views.length > 0 && (
          <Group title="Views">
            {views.map((v) => (
              <Item key={v.id} nav={{ kind: "view", id: v.id }} icon={<Layers size={15} />} label={v.name} />
            ))}
          </Group>
        )}

        {tags.length > 0 && (
          <Group title="Tags" defaultOpen={tags.length <= 12}>
            {tags.map((t) => (
              <Item key={t.id} nav={{ kind: "tag", name: t.name }} icon={<Hash size={14} />} accent={t.color ?? undefined} label={t.name} count={t.open_tasks} />
            ))}
          </Group>
        )}
      </nav>
      <div className="flex items-center gap-1 border-t border-border px-2 py-2">
        <button type="button" onClick={() => openSettings()} className="flex h-8 flex-1 items-center gap-2 rounded-ui-sm px-2 text-[13px] text-muted hover:bg-surface-2 hover:text-fg">
          <Settings size={15} /> Settings
        </button>
        <IconButton label="Toggle light / dark" onClick={() => setAppearance({ mode: dark ? "light" : "dark" })}>
          {dark ? <Sun size={15} /> : <Moon size={15} />}
        </IconButton>
      </div>
    </aside>
  );
}
