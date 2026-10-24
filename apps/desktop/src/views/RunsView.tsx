import { useEffect, useRef, useState } from "react";
import { AlertTriangle, Ban, Bot, CheckCircle2, Copy, GitBranch, Loader2, Play, Square, XCircle } from "lucide-react";
import { formatDistanceStrict, parseISO } from "date-fns";
import { useCall, useRunLog, useRuns } from "../api/hooks";
import type { Run, RunStatus } from "../api/types";
import { Button, Empty } from "../components/ui";
import { cn, formatTimestamp } from "../lib/format";
import { toast } from "../store/toast";
import { useUi } from "../store/ui";

const STATUS: Record<RunStatus, { label: string; cls: string; icon: React.ReactNode }> = {
  running: { label: "running", cls: "text-info", icon: <Loader2 size={14} className="animate-spin" /> },
  succeeded: { label: "finished", cls: "text-success", icon: <CheckCircle2 size={14} /> },
  failed: { label: "failed", cls: "text-danger", icon: <XCircle size={14} /> },
  cancelled: { label: "cancelled", cls: "text-muted", icon: <Ban size={14} /> },
  interrupted: { label: "interrupted", cls: "text-warning", icon: <AlertTriangle size={14} /> },
};

function duration(r: Run) {
  return formatDistanceStrict(parseISO(r.started_at), r.ended_at ? parseISO(r.ended_at) : new Date());
}

function LogPane({ run }: { run: Run }) {
  const running = run.status === "running";
  const { data: log = "" } = useRunLog(run.id, running);
  const box = useRef<HTMLPreElement>(null);
  const stick = useRef(true);
  useEffect(() => {
    const el = box.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [log]);
  return (
    <pre
      ref={box}
      onScroll={(e) => {
        const el = e.currentTarget;
        stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
      }}
      className="selectable min-h-0 flex-1 overflow-auto rounded-ui border border-border bg-bg p-3 font-mono text-[12px] leading-relaxed whitespace-pre-wrap"
    >
      {log || (running ? "Waiting for output…" : "No output.")}
    </pre>
  );
}

export function RunsView() {
  const { data: runs = [], isLoading } = useRuns();
  const select = useUi((s) => s.select);
  const [openId, setOpenId] = useState<number | null>(null);
  const cancel = useCall<{ id: number; force?: boolean }, Run>("cancel_run", { success: () => "Run cancelled" });
  const current = runs.find((r) => r.id === openId) ?? runs[0] ?? null;

  useEffect(() => {
    if (openId === null && runs[0]) setOpenId(runs[0].id);
  }, [runs, openId]);

  if (!isLoading && runs.length === 0) {
    return (
      <Empty
        icon={<Play size={36} />}
        title="No agent runs yet"
        hint="Open a task and press “Run with agent”, or use `tudoli dispatch KEY-12 --with claude`. The agent works in its own git worktree and reports back with comments."
      />
    );
  }

  return (
    <div className="flex h-full min-h-0">
      <div className="w-[340px] shrink-0 overflow-y-auto border-r border-border">
        {runs.map((r) => {
          const st = STATUS[r.status];
          return (
            <button
              key={r.id}
              type="button"
              onClick={() => setOpenId(r.id)}
              className={cn("flex w-full flex-col gap-0.5 border-b border-border/50 px-4 py-2.5 text-left hover:bg-surface-2/60", current?.id === r.id && "bg-surface-2")}
            >
              <div className="flex items-center gap-2">
                <span className={st.cls}>{st.icon}</span>
                <span className="truncate text-[13px] font-medium">{r.task_title}</span>
              </div>
              <div className="flex items-center gap-2 pl-[22px] text-[11.5px] text-muted">
                <span className="font-mono">{r.task_ref}</span>
                <span className="flex items-center gap-1 text-agent">
                  <Bot size={11} />
                  {r.agent}
                </span>
                {r.purpose === "plan" && <span className="rounded bg-accent/10 px-1.5 text-accent">planning</span>}
                <span>{duration(r)}</span>
              </div>
            </button>
          );
        })}
      </div>
      {current && (
        <div className="flex min-w-0 flex-1 flex-col gap-3 p-4">
          <div className="flex flex-wrap items-center gap-3">
            <span className={cn("flex items-center gap-1.5 text-[13px] font-semibold", STATUS[current.status].cls)}>
              {STATUS[current.status].icon}
              {STATUS[current.status].label}
              {current.exit_code !== null && current.status === "failed" && ` (exit ${current.exit_code})`}
            </span>
            <button type="button" onClick={() => select(current.task_ref)} className="font-mono text-[12px] text-accent hover:underline">
              {current.task_ref}
            </button>
            <span className="text-[12px] text-muted">{formatTimestamp(current.started_at)} · {duration(current)}</span>
            {current.branch && (
              <span className="flex items-center gap-1 rounded-full bg-surface-2 px-2 py-0.5 font-mono text-[11px]">
                <GitBranch size={11} />
                {current.branch}
              </span>
            )}
            <div className="ml-auto flex gap-1.5">
              {current.worktree && (
                <Button size="sm" variant="outline" icon={<Copy size={12} />} onClick={() => navigator.clipboard?.writeText(current.worktree!).then(() => toast("Worktree path copied", "success"))}>
                  Copy worktree path
                </Button>
              )}
              {current.status === "running" && (
                <Button size="sm" variant="danger" icon={<Square size={12} />} onClick={() => cancel.mutate({ id: current.id })}>
                  Cancel
                </Button>
              )}
            </div>
          </div>
          <div className="selectable truncate font-mono text-[11.5px] text-muted" title={current.command}>
            $ {current.command}
          </div>
          {current.error && <div className="rounded-ui-sm bg-danger/10 px-3 py-2 text-[12.5px] text-danger">{current.error}</div>}
          <LogPane run={current} />
        </div>
      )}
    </div>
  );
}
