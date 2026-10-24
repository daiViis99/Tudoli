import { useMemo, useState } from "react";
import { Bot, Check, ChevronDown, ChevronRight, ShieldCheck, X } from "lucide-react";
import { parseISO } from "date-fns";
import { useCall, useProposals } from "../api/hooks";
import type { Proposal } from "../api/types";
import { Button, Empty } from "../components/ui";
import { useUi } from "../store/ui";
import { actorLabel, cn, formatTimestamp } from "../lib/format";

function ParamsPreview({ params }: { params: Record<string, unknown> }) {
  const entries = Object.entries(params).filter(([, v]) => v !== null && v !== undefined && !(Array.isArray(v) && v.length === 0) && v !== "");
  if (!entries.length) return null;
  return (
    <dl className="selectable mt-2 grid grid-cols-[110px_1fr] gap-x-3 gap-y-0.5 rounded-ui-sm bg-bg px-3 py-2 font-mono text-[11.5px]">
      {entries.map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-muted">{k}</dt>
          <dd className="break-words">{typeof v === "string" ? v : JSON.stringify(v)}</dd>
        </div>
      ))}
    </dl>
  );
}

function Card({ p, onDecide }: { p: Proposal; onDecide: (id: number, approve: boolean, note?: string) => void }) {
  const select = useUi((s) => s.select);
  const [open, setOpen] = useState(p.kind === "change");
  const [rejecting, setRejecting] = useState(false);
  const [note, setNote] = useState("");
  const pending = p.status === "pending";
  return (
    <div className={cn("rounded-ui border bg-surface px-4 py-3", pending ? "border-border" : "border-border/60 opacity-70")}>
      <div className="flex items-start gap-3">
        <span className={cn("mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full", p.kind === "review" ? "bg-success/12 text-success" : "bg-agent/15 text-agent")}>
          {p.kind === "review" ? <ShieldCheck size={14} /> : <Bot size={14} />}
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-x-2 text-[12px] text-muted">
            <span className="font-semibold text-agent">{actorLabel(p.actor)}</span>
            <span>{p.kind === "review" ? "finished a task" : "proposes a change"}</span>
            <span title={parseISO(p.created_at).toLocaleString()}>{formatTimestamp(p.created_at)}</span>
            {!pending && (
              <span className={cn("rounded-full px-1.5 font-medium", p.status === "approved" ? "bg-success/12 text-success" : "bg-danger/12 text-danger")}>{p.status}</span>
            )}
          </div>
          <div className="mt-0.5 text-[14px] font-medium leading-snug">
            {p.kind === "review" && p.task_ref ? (
              <button type="button" onClick={() => select(p.task_ref)} className="text-left hover:underline">
                {p.summary.replace(/^agent:\S+ finished /, "").replace(/ — review requested$/, "")}
              </button>
            ) : (
              p.summary
            )}
          </div>
          {p.note && <div className="mt-1 text-[12.5px] text-muted">Note: {p.note}</div>}
          {p.kind === "change" && (
            <button type="button" onClick={() => setOpen(!open)} className="mt-1 flex items-center gap-1 text-[12px] text-muted hover:text-fg">
              {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />} Details ({p.method})
            </button>
          )}
          {p.kind === "change" && open && <ParamsPreview params={p.params} />}
          {pending && rejecting && (
            <div className="mt-2 flex gap-2">
              <input
                autoFocus
                value={note}
                onChange={(e) => setNote(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") onDecide(p.id, false, note);
                  if (e.key === "Escape") setRejecting(false);
                }}
                placeholder="Why? The agent will read this…"
                className="h-8 flex-1 rounded-ui-sm border border-border bg-bg px-2.5 text-[13px] outline-none focus:border-accent/60"
              />
              <Button size="sm" variant="danger" onClick={() => onDecide(p.id, false, note)}>
                Reject
              </Button>
            </div>
          )}
        </div>
        {pending && !rejecting && (
          <div className="flex shrink-0 gap-1.5">
            <Button size="sm" variant="outline" icon={<X size={13} />} onClick={() => setRejecting(true)}>
              Reject
            </Button>
            <Button size="sm" variant="primary" icon={<Check size={13} />} onClick={() => onDecide(p.id, true)}>
              Approve
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

export function ReviewInboxView() {
  const { data: all = [], isLoading } = useProposals();
  const decide = useCall<{ id: number; approve: boolean; note?: string }, Proposal>("decide_proposal", {
    success: (p) => (p.status === "approved" ? "Approved" : "Rejected"),
  });
  const pending = useMemo(() => all.filter((p) => p.status === "pending"), [all]);
  const history = useMemo(() => all.filter((p) => p.status !== "pending").slice(0, 25), [all]);
  const byAgent = useMemo(() => {
    const m = new Map<string, Proposal[]>();
    for (const p of pending) m.set(p.actor, [...(m.get(p.actor) ?? []), p]);
    return [...m.entries()];
  }, [pending]);
  const run = (id: number, approve: boolean, note?: string) => decide.mutate({ id, approve, note: note?.trim() || undefined });
  const approveAll = (list: Proposal[]) => list.forEach((p) => run(p.id, true));

  return (
    <div className="space-y-6 px-4 pt-3 pb-24">
      {!isLoading && pending.length === 0 && (
        <Empty
          icon={<ShieldCheck size={36} />}
          title="Nothing waiting for you"
          hint="When an agent in review mode finishes a task, or an agent in suggest mode proposes a change, it shows up here. Set each agent's autonomy in Settings → Agents & permissions."
        />
      )}
      {byAgent.map(([actor, list]) => (
        <section key={actor} className="space-y-2">
          <div className="flex items-center gap-2">
            <Bot size={14} className="text-agent" />
            <h3 className="text-[13px] font-semibold">{actorLabel(actor)}</h3>
            <span className="text-[12px] text-muted">{list.length} waiting</span>
            {list.length > 1 && (
              <Button size="sm" variant="ghost" className="ml-auto" onClick={() => approveAll(list)}>
                Approve all
              </Button>
            )}
          </div>
          {list.map((p) => (
            <Card key={p.id} p={p} onDecide={run} />
          ))}
        </section>
      ))}
      {history.length > 0 && (
        <section className="space-y-2">
          <h3 className="text-[11px] font-semibold uppercase tracking-wider text-muted">Recently decided</h3>
          {history.map((p) => (
            <Card key={p.id} p={p} onDecide={run} />
          ))}
        </section>
      )}
    </div>
  );
}
