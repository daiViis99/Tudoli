import { Bot, CalendarClock, Check, Lock, Repeat, X } from "lucide-react";
import { parseISO } from "date-fns";
import type { Priority, Status, StatusCategory, Task } from "../api/types";
import { agentName, cn, describeRecurrence, formatWhen, isDueToday, isOverdue } from "../lib/format";

export function StatusIcon({
  category,
  color,
  size = 16,
  className,
}: {
  category: StatusCategory;
  color?: string | null;
  size?: number;
  className?: string;
}) {
  const c = color ?? { todo: "var(--muted)", in_progress: "var(--info)", done: "var(--success)", cancelled: "var(--danger)" }[category];
  const r = size / 2 - 1.5;
  const mid = size / 2;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className={cn("shrink-0", className)} aria-hidden>
      {category === "todo" && <circle cx={mid} cy={mid} r={r} fill="none" stroke={c} strokeWidth={1.6} />}
      {category === "in_progress" && (
        <>
          <circle cx={mid} cy={mid} r={r} fill="none" stroke={c} strokeWidth={1.6} />
          <path d={`M ${mid} ${mid - r + 2.5} A ${r - 2.5} ${r - 2.5} 0 0 1 ${mid} ${mid + r - 2.5} Z`} fill={c} />
        </>
      )}
      {category === "done" && (
        <>
          <circle cx={mid} cy={mid} r={r + 0.5} fill={c} />
          <path
            d={`M ${mid - r * 0.45} ${mid + 0.2} l ${r * 0.32} ${r * 0.32} l ${r * 0.6} ${-r * 0.65}`}
            fill="none"
            stroke="var(--bg)"
            strokeWidth={1.7}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </>
      )}
      {category === "cancelled" && (
        <>
          <circle cx={mid} cy={mid} r={r + 0.5} fill={c} opacity={0.85} />
          <path d={`M ${mid - r * 0.4} ${mid - r * 0.4} L ${mid + r * 0.4} ${mid + r * 0.4} M ${mid + r * 0.4} ${mid - r * 0.4} L ${mid - r * 0.4} ${mid + r * 0.4}`} stroke="var(--bg)" strokeWidth={1.6} strokeLinecap="round" />
        </>
      )}
    </svg>
  );
}

const PRIORITY_COLOR: Record<Priority, string> = {
  urgent: "var(--danger)",
  high: "var(--warning)",
  medium: "var(--info)",
  low: "var(--muted)",
  none: "var(--muted)",
};

export const PRIORITY_LABEL: Record<Priority, string> = {
  urgent: "Urgent",
  high: "High",
  medium: "Medium",
  low: "Low",
  none: "No priority",
};

export function PriorityIcon({ priority, size = 14 }: { priority: Priority; size?: number }) {
  if (priority === "urgent") {
    return (
      <svg width={size} height={size} viewBox="0 0 14 14" aria-label="Urgent priority" className="shrink-0">
        <rect x="1" y="1" width="12" height="12" rx="3" fill={PRIORITY_COLOR.urgent} />
        <rect x="6.2" y="3.4" width="1.6" height="4.8" rx="0.8" fill="var(--bg)" />
        <circle cx="7" cy="10.2" r="0.95" fill="var(--bg)" />
      </svg>
    );
  }
  const level = { none: 0, low: 1, medium: 2, high: 3 }[priority];
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" aria-label={PRIORITY_LABEL[priority]} className="shrink-0">
      {[0, 1, 2].map((i) => (
        <rect
          key={i}
          x={2 + i * 4}
          y={10 - i * 3}
          width="2.6"
          height={3 + i * 3}
          rx="0.8"
          fill={i < level ? PRIORITY_COLOR[priority] : "var(--border)"}
        />
      ))}
    </svg>
  );
}

export function AgentBadge({ actor, claimed, compact }: { actor: string; claimed?: boolean; compact?: boolean }) {
  const name = agentName(actor);
  if (!name) return null;
  return (
    <span
      title={claimed ? `Claimed by ${name}` : `Assigned to ${name}`}
      className={cn(
        "inline-flex h-5 max-w-[140px] items-center gap-1 rounded-full px-1.5 text-[11px] font-medium",
        claimed ? "bg-agent/15 text-agent" : "border border-dashed border-agent/50 text-agent",
      )}
    >
      <Bot size={12} className={cn(claimed && "animate-pulse")} />
      {!compact && <span className="truncate">{name}</span>}
    </span>
  );
}

export function TagChip({ name, onRemove, onClick }: { name: string; onRemove?: () => void; onClick?: () => void }) {
  return (
    <span
      onClick={onClick}
      className={cn(
        "inline-flex h-5 items-center gap-0.5 rounded-full bg-surface-2 px-2 text-[11px] text-muted",
        onClick && "hover:text-fg",
      )}
    >
      <span className="opacity-60">#</span>
      {name}
      {onRemove && (
        <button type="button" aria-label={`Remove ${name}`} onClick={onRemove} className="-mr-1 ml-0.5 rounded-full p-0.5 hover:bg-border">
          <X size={10} />
        </button>
      )}
    </span>
  );
}

export function DueBadge({ task }: { task: Task }) {
  if (!task.due_at) return null;
  const overdue = isOverdue(task);
  const today = isDueToday(task);
  return (
    <span
      title={`Due ${parseISO(task.due_at).toLocaleString()}`}
      className={cn(
        "inline-flex items-center gap-1 whitespace-nowrap text-[12px]",
        overdue ? "text-danger" : today ? "text-warning" : "text-muted",
      )}
    >
      <CalendarClock size={12} />
      {formatWhen(task.due_at, task.due_all_day)}
      {task.recurrence && <Repeat size={11} className="opacity-70" aria-label={describeRecurrence(task.recurrence)} />}
    </span>
  );
}

export function BlockedBadge({ task }: { task: Task }) {
  if (!task.blocked) return null;
  return (
    <span
      title={`Waiting for ${task.blocked_by.join(", ")}`}
      className="inline-flex h-5 items-center gap-1 rounded-full bg-danger/10 px-1.5 text-[11px] font-medium text-danger"
    >
      <Lock size={11} />
      {task.blocked_by.length > 1 ? `${task.blocked_by.length} blockers` : task.blocked_by[0]}
    </span>
  );
}

export function SubtaskProgress({ task }: { task: Task }) {
  if (!task.subtasks_total) return null;
  const pct = task.subtasks_done / task.subtasks_total;
  return (
    <span className="inline-flex items-center gap-1 text-[11px] text-muted" title={`${task.subtasks_done}/${task.subtasks_total} subtasks done`}>
      <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden>
        <circle cx="6" cy="6" r="4.5" fill="none" stroke="var(--border)" strokeWidth="2" />
        <circle
          cx="6"
          cy="6"
          r="4.5"
          fill="none"
          stroke="var(--success)"
          strokeWidth="2"
          strokeDasharray={`${pct * 28.3} 28.3`}
          transform="rotate(-90 6 6)"
        />
      </svg>
      {task.subtasks_done}/{task.subtasks_total}
    </span>
  );
}

/** Round checkbox that completes / reopens a task. */
export function TaskCheck({ task, status, onToggle }: { task: Task; status?: Status; onToggle: () => void }) {
  const closed = task.category === "done" || task.category === "cancelled";
  return (
    <button
      type="button"
      aria-label={closed ? `Reopen ${task.ref}` : `Complete ${task.ref}`}
      onClick={(e) => {
        e.stopPropagation();
        onToggle();
      }}
      className="group/check relative flex h-5 w-5 shrink-0 items-center justify-center rounded-full"
    >
      <span className={cn("transition-opacity", !closed && "group-hover/check:opacity-0")}>
        <StatusIcon category={task.category} color={status?.color} />
      </span>
      {!closed && (
        <span className="absolute inset-0 flex items-center justify-center opacity-0 transition-opacity group-hover/check:opacity-100">
          <span className="flex h-4 w-4 items-center justify-center rounded-full border-[1.6px] border-success text-success">
            <Check size={10} strokeWidth={3} />
          </span>
        </span>
      )}
    </button>
  );
}
