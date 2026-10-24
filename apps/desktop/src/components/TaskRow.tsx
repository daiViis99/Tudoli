import { memo, useEffect, useRef } from "react";
import { CalendarRange, MessageSquareText } from "lucide-react";
import { format, parseISO } from "date-fns";
import type { Status, Task } from "../api/types";
import { usePrefs } from "../store/prefs";
import { useUi } from "../store/ui";
import { cn, isClosed } from "../lib/format";
import { AgentBadge, BlockedBadge, DueBadge, PriorityIcon, SubtaskProgress, TagChip, TaskCheck } from "./TaskBits";

export const TaskRow = memo(function TaskRow({
  task,
  status,
  depth = 0,
  showProject,
  onToggle,
  dragHandle,
}: {
  task: Task;
  status?: Status;
  depth?: number;
  showProject?: boolean;
  onToggle: (t: Task) => void;
  dragHandle?: React.ReactNode;
}) {
  const selected = useUi((s) => s.selected === task.ref);
  const select = useUi((s) => s.select);
  const showRefs = usePrefs((s) => s.appearance.showRefs);
  const ref = useRef<HTMLDivElement>(null);
  const closed = isClosed(task);
  const byAgent = task.updated_by.startsWith("agent:");
  const recentAgentEdit = byAgent && Date.now() - parseISO(task.updated_at).getTime() < 15_000;

  useEffect(() => {
    if (selected) ref.current?.scrollIntoView({ block: "nearest" });
  }, [selected]);

  return (
    <div
      ref={ref}
      role="row"
      aria-selected={selected}
      data-ref={task.ref}
      onClick={() => select(selected ? null : task.ref)}
      style={{ paddingLeft: 12 + depth * 22 }}
      className={cn(
        "group relative flex min-h-row items-center gap-2.5 border-b border-border/50 pr-3 transition-colors",
        selected ? "bg-accent/8" : "hover:bg-surface-2/70",
        recentAgentEdit && "flash-agent",
      )}
    >
      {selected && <span className="absolute inset-y-0 left-0 w-[2px] bg-accent" />}
      {dragHandle}
      <TaskCheck task={task} status={status} onToggle={() => onToggle(task)} />
      <span className="flex w-3.5 shrink-0 justify-center">{task.priority !== "none" && <PriorityIcon priority={task.priority} />}</span>
      {showRefs && (
        <span className="w-[62px] shrink-0 truncate font-mono text-[11px] text-muted/80">{task.ref}</span>
      )}
      <span className={cn("min-w-0 flex-1 truncate", closed && "text-muted line-through decoration-muted/50")}>{task.title}</span>
      <div className="flex shrink-0 items-center gap-2">
        {task.category === "in_progress" && status && status.name !== "In Progress" && (
          <span className="rounded-full px-1.5 text-[11px]" style={{ color: status.color ?? undefined, background: `color-mix(in srgb, ${status.color ?? "var(--muted)"} 14%, transparent)` }}>
            {status.name}
          </span>
        )}
        {task.description.trim() && <MessageSquareText size={12} className="text-muted/60" aria-label="Has description" />}
        <BlockedBadge task={task} />
        <SubtaskProgress task={task} />
        <span className="hidden gap-1 md:flex">
          {task.tags.slice(0, 3).map((t) => (
            <TagChip key={t} name={t} />
          ))}
        </span>
        {task.scheduled_start && (
          <span className="inline-flex items-center gap-1 text-[12px] text-info" title="Scheduled time block">
            <CalendarRange size={12} />
            {format(parseISO(task.scheduled_start), "EEE HH:mm")}
          </span>
        )}
        <DueBadge task={task} />
        {showProject && <span className="rounded bg-surface-2 px-1.5 font-mono text-[10.5px] text-muted">{task.project_key}</span>}
        {task.claimed_by ? (
          <AgentBadge actor={task.claimed_by} claimed />
        ) : (
          task.assignee?.startsWith("agent:") && <AgentBadge actor={task.assignee} />
        )}
      </div>
    </div>
  );
});
