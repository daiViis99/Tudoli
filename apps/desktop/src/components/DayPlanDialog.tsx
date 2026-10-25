import { useEffect, useMemo, useState } from "react";
import { CalendarClock, Loader2, Repeat, X } from "lucide-react";
import { format, parseISO } from "date-fns";
import { call } from "../api/client";
import { invalidateAll } from "../api/hooks";
import type { DayPlan } from "../api/types";
import { cn, errorMessage } from "../lib/format";
import { queryClient } from "../lib/queryClient";
import { toast } from "../store/toast";
import { useUi } from "../store/ui";
import { Button, IconButton } from "./ui";

const hm = (iso: string) => format(parseISO(iso), "HH:mm");

/** "Plan my day": a proposed timeline around what is already scheduled; pick what to accept. */
export function DayPlanDialog() {
  const date = useUi((s) => s.dayPlan);
  const close = useUi((s) => s.closeDayPlan);
  const open = useUi((s) => s.openDayPlan);
  const [hours, setHours] = useState({ start: "", end: "" });
  // the hours the plan was last computed with (changes on blur, not on every keystroke)
  const [applied, setApplied] = useState({ start: "", end: "" });
  const [plan, setPlan] = useState<DayPlan | null>(null);
  const [skip, setSkip] = useState<Set<string>>(new Set());
  const [defer, setDefer] = useState<Set<string>>(new Set());
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!date) return;
    let cancelled = false;
    setPlan(null);
    setError(null);
    call<DayPlan>("plan_day", { date, start: applied.start || undefined, end: applied.end || undefined })
      .then((p) => {
        if (cancelled) return;
        setPlan(p);
        setSkip(new Set());
        setDefer(new Set());
        setHours((h) => (h.start ? h : { start: hm(p.day_start), end: hm(p.day_end) }));
      })
      .catch((e) => !cancelled && setError(errorMessage(e)));
    return () => {
      cancelled = true;
    };
  }, [date, applied]);

  const timeline = useMemo(() => {
    if (!plan) return [];
    return [...plan.fixed.map((b) => ({ ...b, fixed: true })), ...plan.blocks.map((b) => ({ ...b, fixed: false }))].sort((a, b) => a.start.localeCompare(b.start));
  }, [plan]);

  if (!date) return null;
  const accepted = plan?.blocks.filter((b) => !skip.has(b.ref)) ?? [];

  const toggle = (set: Set<string>, ref: string, setter: (s: Set<string>) => void) => {
    const next = new Set(set);
    if (!next.delete(ref)) next.add(ref);
    setter(next);
  };

  const apply = async () => {
    if (!plan) return;
    setBusy(true);
    try {
      await call("apply_day_plan", {
        blocks: accepted.map((b) => ({ ref: b.ref, start: b.start, end: b.end })),
        defer: [...defer],
        defer_to: "tomorrow",
      });
      await invalidateAll(queryClient);
      toast(`Scheduled ${accepted.length} task${accepted.length === 1 ? "" : "s"}${defer.size ? `, moved ${defer.size} to tomorrow` : ""}`, "success");
      close();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const commitHours = async (key: "plan.day_start" | "plan.day_end", value: string) => {
    if (!/^\d{1,2}:\d{2}$/.test(value)) return;
    const padded = value.padStart(5, "0");
    await call("set_setting", { key, value: padded }).catch(() => {});
    const next = { ...hours, [key === "plan.day_start" ? "start" : "end"]: padded };
    setHours(next);
    if (next.start !== applied.start || next.end !== applied.end) setApplied(next);
  };

  return (
    <div className="fixed inset-0 z-40 flex items-start justify-center bg-black/30 p-6 pt-[8vh] backdrop-blur-[2px]" onMouseDown={close}>
      <div role="dialog" aria-label="Plan my day" onMouseDown={(e) => e.stopPropagation()} className="animate-in flex max-h-[84vh] w-[min(640px,94vw)] flex-col rounded-ui-lg border border-border bg-surface shadow-2xl shadow-black/30">
        <div className="flex items-center gap-2 border-b border-border px-5 py-3">
          <CalendarClock size={16} className="text-accent" />
          <h2 className="flex-1 text-[14px] font-semibold">Plan {plan ? format(parseISO(plan.day_start), "EEEE d MMMM") : "my day"}</h2>
          {(["today", "tomorrow"] as const).map((d) => (
            <button key={d} type="button" onClick={() => open(d)} className={cn("rounded-ui-sm px-2 py-1 text-[12px] capitalize", date === d ? "bg-accent/10 text-accent" : "text-muted hover:text-fg")}>
              {d}
            </button>
          ))}
          <IconButton label="Close" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-5 py-4">
          <div className="flex items-center gap-2 text-[12.5px] text-muted">
            Working hours
            <input value={hours.start} onChange={(e) => setHours({ ...hours, start: e.target.value })} onBlur={() => void commitHours("plan.day_start", hours.start)} aria-label="Day start" className="h-7 w-[72px] rounded-ui-sm border border-border bg-bg px-2 text-center font-mono text-[12.5px] text-fg outline-none focus:border-accent" />
            –
            <input value={hours.end} onChange={(e) => setHours({ ...hours, end: e.target.value })} onBlur={() => void commitHours("plan.day_end", hours.end)} aria-label="Day end" className="h-7 w-[72px] rounded-ui-sm border border-border bg-bg px-2 text-center font-mono text-[12.5px] text-fg outline-none focus:border-accent" />
            {plan && (
              <span className="ml-auto">
                {plan.planned_min} min planned · {plan.free_min} min free
              </span>
            )}
          </div>
          {error && <div className="rounded-ui-sm bg-danger/10 px-3 py-2 text-[12.5px] text-danger">{error}</div>}
          {!plan && !error && <Loader2 size={16} className="animate-spin text-muted" />}
          {plan && timeline.length === 0 && plan.leftovers.length === 0 && <p className="text-[13px] text-muted">Nothing is due or in progress for this day. Add tasks with a due date, or enjoy the free time.</p>}
          {timeline.length > 0 && (
            <ol className="space-y-1.5" aria-label="Timeline">
              {timeline.map((b) => (
                <li key={`${b.ref}-${b.start}`} className={cn("flex items-center gap-3 rounded-ui border px-3 py-2 text-[13px]", b.fixed ? "border-border bg-surface-2/50 text-muted" : skip.has(b.ref) ? "border-dashed border-border opacity-50" : "border-accent/40 bg-accent/5")}>
                  {b.fixed ? (
                    <span className="w-4" />
                  ) : (
                    <input type="checkbox" checked={!skip.has(b.ref)} onChange={() => toggle(skip, b.ref, setSkip)} aria-label={`Schedule ${b.title}`} className="accent-[var(--accent)]" />
                  )}
                  <span className="w-[92px] shrink-0 font-mono text-[12px]">
                    {hm(b.start)}–{hm(b.end)}
                  </span>
                  <span className="min-w-0 flex-1 truncate">
                    <span className="font-mono text-[11.5px] text-muted">{b.ref}</span> {b.title}
                  </span>
                  <span className="shrink-0 text-[11.5px] text-muted">{b.fixed ? "scheduled" : b.reason}</span>
                </li>
              ))}
            </ol>
          )}
          {plan && plan.leftovers.length > 0 && (
            <div className="space-y-1.5">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-muted">Did not fit</div>
              {plan.leftovers.map((l) => (
                <label key={l.ref} className="flex items-center gap-3 rounded-ui border border-border px-3 py-2 text-[13px]">
                  <input type="checkbox" checked={defer.has(l.ref)} onChange={() => toggle(defer, l.ref, setDefer)} aria-label={`Move ${l.title} to tomorrow`} className="accent-[var(--accent)]" />
                  <span className="min-w-0 flex-1 truncate">
                    <span className="font-mono text-[11.5px] text-muted">{l.ref}</span> {l.title}
                  </span>
                  <span className="shrink-0 text-[11.5px] text-muted">{l.reason} · tick to move to tomorrow</span>
                </label>
              ))}
            </div>
          )}
          {plan && plan.habits_due.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 text-[12.5px] text-muted">
              <Repeat size={13} /> Habits for this day:
              {plan.habits_due.map((h) => (
                <span key={h.id} className="rounded-full border border-border px-2 py-0.5 text-fg">
                  {h.name}
                </span>
              ))}
            </div>
          )}
        </div>
        <div className="flex items-center gap-3 border-t border-border px-5 py-3">
          <span className="text-[12px] text-muted">Nothing changes until you apply.</span>
          <Button className="ml-auto" variant="outline" onClick={close}>
            Close
          </Button>
          <Button variant="primary" disabled={busy || (accepted.length === 0 && defer.size === 0)} onClick={apply} icon={busy ? <Loader2 size={13} className="animate-spin" /> : undefined}>
            Schedule {accepted.length} {accepted.length === 1 ? "task" : "tasks"}
          </Button>
        </div>
      </div>
    </div>
  );
}
