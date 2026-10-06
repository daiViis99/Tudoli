import { useEffect, useMemo, useState } from "react";
import { Activity, Bot, CircleUser, Hourglass, Inbox } from "lucide-react";
import { formatDistanceToNowStrict, parseISO, format } from "date-fns";
import { useAgenda, useAgents, useEvents, useStatuses, useTasks, useToggleDone } from "../api/hooks";
import type { Task, TudoliEvent } from "../api/types";
import { TaskRow } from "../components/TaskRow";
import { Empty, Kbd } from "../components/ui";
import { useUi } from "../store/ui";
import { actorLabel, agentName, cn, relativeDay } from "../lib/format";

function SectionHeader({ icon, title, count, hint }: { icon: React.ReactNode; title: string; count?: number; hint?: string }) {
  return (
    <div className="flex items-center gap-2 px-4 pt-5 pb-2">
      <span className="text-muted">{icon}</span>
      <h3 className="text-[13px] font-semibold">{title}</h3>
      {count !== undefined && <span className="text-[12px] text-muted">{count}</span>}
      {hint && <span className="ml-auto text-[11.5px] text-muted">{hint}</span>}
    </div>
  );
}

export function AgentQueueView() {
  const toggle = useToggleDone();
  const setVisible = useUi((s) => s.setVisible);
  const { data: statuses = [] } = useStatuses();
  const { data: agents = [] } = useAgents();
  const { data: working = [] } = useTasks({ claimed_by: "any" });
  const { data: queued = [] } = useTasks({ assignee: "agent:*", claimed_by: "none", sort: "priority" });
  const weekAgo = useMemo(() => format(new Date(Date.now() - 7 * 864e5), "yyyy-MM-dd"), []);
  const { data: finished = [] } = useTasks({ completed_after: weekAgo, claimed_by: "any", sort: "updated", limit: 20 });

  useEffect(() => {
    setVisible([...working, ...queued, ...finished].map((t) => t.ref));
  }, [working, queued, finished, setVisible]);

  const statusOf = (t: Task) => statuses.find((s) => s.id === t.status_id);
  const rows = (list: Task[]) => list.map((t) => <TaskRow key={t.id} task={t} status={statusOf(t)} showProject onToggle={toggle} />);

  return (
    <div className="pb-24">
      {agents.length > 0 && (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-2 px-4 pt-2">
          {agents.map((a) => {
            const active = Date.now() - parseISO(a.last_seen).getTime() < 10 * 60_000;
            return (
              <div key={a.name} className="flex items-center gap-2.5 rounded-ui border border-border bg-surface px-3 py-2">
                <span className={cn("flex h-8 w-8 items-center justify-center rounded-full", active ? "bg-agent/15 text-agent" : "bg-surface-2 text-muted")}>
                  <Bot size={16} />
                </span>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[13px] font-medium">{a.name}</div>
                  <div className="text-[11.5px] text-muted">
                    {active ? "active now" : `seen ${formatDistanceToNowStrict(parseISO(a.last_seen))} ago`}
                    {a.active_claims > 0 && ` · ${a.active_claims} working`}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
      <SectionHeader icon={<Hourglass size={14} />} title="In progress by agents" count={working.length} />
      {working.length ? rows(working) : <p className="px-4 pb-2 text-[12.5px] text-muted">No agent is working on anything right now.</p>}
      <SectionHeader icon={<Inbox size={14} />} title="Queued for agents" count={queued.length} hint="Press A on any task to hand it to agents" />
      {queued.length ? (
        rows(queued)
      ) : (
        <p className="px-4 pb-2 text-[12.5px] text-muted">
          Queue is empty. Assign a task with <Kbd combo="a" /> or type <code className="font-mono">&gt;agent</code> in quick add.
        </p>
      )}
      {finished.length > 0 && (
        <>
          <SectionHeader icon={<Activity size={14} />} title="Finished by agents this week" count={finished.length} />
          {rows(finished)}
        </>
      )}
      {agents.length === 0 && (
        <Empty
          icon={<Bot size={36} />}
          title="No agents connected yet"
          hint="Connect Claude Code, Codex or Cursor via the tudoli CLI or MCP server — see Settings → Integrations."
        >
          <button type="button" className="mt-2 text-[13px] text-accent hover:underline" onClick={() => useUi.getState().openSettings("integrations")}>
            Set up an agent
          </button>
        </Empty>
      )}
    </div>
  );
}

function EventLine({ e }: { e: TudoliEvent }) {
  const select = useUi((s) => s.select);
  const agent = agentName(e.actor);
  const ref = (e.data?.ref as string | undefined) ?? (e.entity === "task" ? e.summary.match(/[A-Z][A-Z0-9]*-\d+/)?.[0] : undefined);
  return (
    <div
      onClick={() => ref && e.action !== "task.deleted" && select(ref)}
      className={cn("flex items-start gap-3 border-b border-border/40 px-4 py-2 text-[13px]", ref && "hover:bg-surface-2/60")}
    >
      <span className={cn("mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-full", agent ? "bg-agent/15 text-agent" : "bg-surface-2 text-muted")}>
        {agent ? <Bot size={13} /> : <CircleUser size={13} />}
      </span>
      <div className="min-w-0 flex-1">
        <span className={cn("font-medium", agent && "text-agent")}>{actorLabel(e.actor)}</span> <span className="text-fg/90">{e.summary}</span>
      </div>
      <span className="shrink-0 text-[11.5px] text-muted" title={parseISO(e.ts).toLocaleString()}>
        {format(parseISO(e.ts), "HH:mm")}
      </span>
    </div>
  );
}

export function ActivityView() {
  const [actor, setActor] = useState<"" | "agents" | "user">("");
  const { data: events = [], isLoading } = useEvents({ actor: actor || undefined, limit: 300 });
  const days = useMemo(() => {
    const m = new Map<string, TudoliEvent[]>();
    for (const e of events) {
      const k = format(parseISO(e.ts), "yyyy-MM-dd");
      m.set(k, [...(m.get(k) ?? []), e]);
    }
    return [...m.entries()];
  }, [events]);
  return (
    <div className="pb-24">
      <div className="flex gap-1 px-4 pb-2">
        {(
          [
            ["", "Everyone"],
            ["agents", "Agents"],
            ["user", "You"],
          ] as const
        ).map(([k, label]) => (
          <button
            key={k}
            type="button"
            onClick={() => setActor(k)}
            className={cn("rounded-full px-3 py-1 text-[12px]", actor === k ? "bg-accent text-accent-fg" : "bg-surface-2 text-muted hover:text-fg")}
          >
            {label}
          </button>
        ))}
      </div>
      {!isLoading && events.length === 0 && <Empty icon={<Activity size={32} />} title="No activity yet" hint="Every change — by you or an agent — shows up here." />}
      {days.map(([day, list]) => (
        <div key={day}>
          <div className="sticky top-0 z-10 bg-bg/95 px-4 py-1.5 text-[12px] font-semibold text-muted backdrop-blur">{relativeDay(parseISO(day))}</div>
          {list.map((e) => (
            <EventLine key={e.seq} e={e} />
          ))}
        </div>
      ))}
    </div>
  );
}

export function UpcomingView({ project }: { project?: string }) {
  const toggle = useToggleDone();
  const setVisible = useUi((s) => s.setVisible);
  const { data: statuses = [] } = useStatuses();
  const { data: days = [], isLoading } = useAgenda(14, project);
  useEffect(() => setVisible(days.flatMap((d) => d.tasks.map((t) => t.ref))), [days, setVisible]);
  if (!isLoading && days.length === 0) {
    return <Empty title="Nothing planned for the next two weeks" hint="Give tasks a due date with @tomorrow or schedule them in the calendar." />;
  }
  return (
    <div className="pb-24">
      {days.map((d) => (
        <div key={(d.overdue ? "overdue-" : "") + d.date}>
          <div className={cn("sticky top-0 z-10 flex items-baseline gap-2 bg-bg/95 px-4 pt-4 pb-1.5 backdrop-blur", d.overdue && "text-danger")}>
            <span className="text-[13px] font-semibold">{d.overdue ? "Overdue" : relativeDay(parseISO(d.date))}</span>
            {!d.overdue && <span className="text-[12px] text-muted">{format(parseISO(d.date), "EEE, MMM d")}</span>}
            <span className="text-[12px] text-muted">{d.tasks.length}</span>
          </div>
          {d.tasks.map((t) => (
            <TaskRow key={t.id} task={t} status={statuses.find((s) => s.id === t.status_id)} showProject onToggle={toggle} />
          ))}
        </div>
      ))}
    </div>
  );
}
