import { useEffect, useMemo, useState } from "react";
import {
  DndContext,
  DragOverlay,
  PointerSensor,
  closestCorners,
  useDroppable,
  useSensor,
  useSensors,
  type DragEndEvent,
  type DragStartEvent,
} from "@dnd-kit/core";
import { SortableContext, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Plus } from "lucide-react";
import { useCreateTask, useToggleDone, useUpdateTask } from "../api/hooks";
import type { Status, Task } from "../api/types";
import { AgentBadge, BlockedBadge, DueBadge, PriorityIcon, StatusIcon, SubtaskProgress, TagChip, TaskCheck } from "../components/TaskBits";
import { usePrefs } from "../store/prefs";
import { useUi } from "../store/ui";
import { cn, isClosed } from "../lib/format";

function Card({ task, status, overlay }: { task: Task; status?: Status; overlay?: boolean }) {
  const selected = useUi((s) => s.selected === task.ref);
  const select = useUi((s) => s.select);
  const showRefs = usePrefs((s) => s.appearance.showRefs);
  const toggle = useToggleDone();
  return (
    <div
      onClick={() => select(selected ? null : task.ref)}
      className={cn(
        "group rounded-ui border bg-surface p-2.5 text-[13px] shadow-sm transition-shadow",
        selected ? "border-accent/60 shadow-[0_0_0_2px_color-mix(in_srgb,var(--accent)_20%,transparent)]" : "border-border hover:shadow-md",
        overlay && "rotate-[1.5deg] shadow-xl",
      )}
    >
      <div className="flex items-start gap-2">
        <span className="mt-[1px]">
          <TaskCheck task={task} status={status} onToggle={() => toggle(task)} />
        </span>
        <span className={cn("min-w-0 flex-1 leading-snug", isClosed(task) && "text-muted line-through")}>{task.title}</span>
        {task.priority !== "none" && <PriorityIcon priority={task.priority} />}
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-1.5 pl-7">
        {showRefs && <span className="font-mono text-[10.5px] text-muted/80">{task.ref}</span>}
        <BlockedBadge task={task} />
        <DueBadge task={task} />
        <SubtaskProgress task={task} />
        {task.tags.slice(0, 2).map((t) => (
          <TagChip key={t} name={t} />
        ))}
        {task.claimed_by ? <AgentBadge actor={task.claimed_by} claimed compact /> : task.assignee?.startsWith("agent:") && <AgentBadge actor={task.assignee} compact />}
      </div>
    </div>
  );
}

function SortableCard({ task, status }: { task: Task; status?: Status }) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: task.id, data: { task } });
  return (
    <div ref={setNodeRef} style={{ transform: CSS.Transform.toString(transform), transition }} className={cn(isDragging && "opacity-30")} {...attributes} {...listeners}>
      <Card task={task} status={status} />
    </div>
  );
}

function Column({ status, tasks, onAdd }: { status: Status; tasks: Task[]; onAdd: (title: string) => void }) {
  const { setNodeRef, isOver } = useDroppable({ id: `col-${status.id}`, data: { status } });
  const [adding, setAdding] = useState(false);
  const [title, setTitle] = useState("");
  return (
    <div className="flex w-[280px] shrink-0 flex-col">
      <div className="flex items-center gap-2 px-1.5 pb-2">
        <StatusIcon category={status.category} color={status.color} size={14} />
        <span className="text-[13px] font-semibold">{status.name}</span>
        <span className="text-[12px] text-muted">{tasks.length}</span>
        <button type="button" aria-label={`Add to ${status.name}`} onClick={() => setAdding(true)} className="ml-auto rounded p-0.5 text-muted hover:bg-surface-2 hover:text-fg">
          <Plus size={14} />
        </button>
      </div>
      <div
        ref={setNodeRef}
        className={cn("flex min-h-[120px] flex-1 flex-col gap-2 rounded-ui p-1.5 transition-colors", isOver ? "bg-accent/8" : "bg-surface-2/50")}
      >
        {adding && (
          <input
            autoFocus
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={() => {
              setAdding(false);
              setTitle("");
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter" && title.trim()) {
                onAdd(title.trim());
                setTitle("");
              }
              if (e.key === "Escape") setAdding(false);
            }}
            placeholder="Task title…"
            className="h-9 rounded-ui border border-accent/50 bg-surface px-2.5 text-[13px] outline-none"
          />
        )}
        <SortableContext items={tasks.map((t) => t.id)} strategy={verticalListSortingStrategy}>
          {tasks.map((t) => (
            <SortableCard key={t.id} task={t} status={status} />
          ))}
        </SortableContext>
      </div>
    </div>
  );
}

export function KanbanView({ tasks, statuses, project, showClosed }: { tasks: Task[]; statuses: Status[]; project?: string; showClosed: boolean }) {
  const update = useUpdateTask();
  const create = useCreateTask();
  const setVisible = useUi((s) => s.setVisible);
  const [active, setActive] = useState<Task | null>(null);
  const [local, setLocal] = useState(tasks);
  useEffect(() => setLocal(tasks), [tasks]);

  const columns = useMemo(
    () => statuses.filter((s) => showClosed || s.category !== "cancelled"),
    [statuses, showClosed],
  );
  const byStatus = useMemo(() => {
    const m = new Map<number, Task[]>();
    for (const s of columns) m.set(s.id, []);
    for (const t of [...local].sort((a, b) => a.position - b.position)) m.get(t.status_id)?.push(t);
    return m;
  }, [local, columns]);

  useEffect(() => {
    setVisible(columns.flatMap((c) => (byStatus.get(c.id) ?? []).map((t) => t.ref)));
  }, [columns, byStatus, setVisible]);

  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }));

  const onDragStart = (e: DragStartEvent) => setActive((e.active.data.current?.task as Task) ?? null);
  const onDragEnd = (e: DragEndEvent) => {
    setActive(null);
    const task = e.active.data.current?.task as Task | undefined;
    if (!task || !e.over) return;
    const overTask = e.over.data.current?.task as Task | undefined;
    const overStatus = (e.over.data.current?.status as Status | undefined) ?? statuses.find((s) => s.id === overTask?.status_id);
    if (!overStatus) return;
    const column = (byStatus.get(overStatus.id) ?? []).filter((t) => t.id !== task.id);
    let position: number;
    if (overTask && overTask.id !== task.id) {
      const idx = column.findIndex((t) => t.id === overTask.id);
      const prev = column[idx - 1]?.position;
      const movingDown = overTask.status_id === task.status_id && overTask.position > task.position;
      position = movingDown
        ? (overTask.position + (column[idx + 1]?.position ?? overTask.position + 2)) / 2
        : ((prev ?? overTask.position - 2) + overTask.position) / 2;
    } else {
      position = (column[column.length - 1]?.position ?? 0) + 1;
    }
    if (overStatus.id === task.status_id && Math.abs(position - task.position) < 1e-9) return;
    setLocal((l) => l.map((t) => (t.id === task.id ? { ...t, status_id: overStatus.id, status: overStatus.name, category: overStatus.category, position } : t)));
    update.mutate({ ref: task.ref, position, ...(overStatus.id !== task.status_id ? { status: overStatus.name } : {}) });
  };

  return (
    <DndContext sensors={sensors} collisionDetection={closestCorners} onDragStart={onDragStart} onDragEnd={onDragEnd} onDragCancel={() => setActive(null)}>
      <div className="flex h-full gap-3 overflow-x-auto px-4 pt-2 pb-6">
        {columns.map((s) => (
          <Column
            key={s.id}
            status={s}
            tasks={byStatus.get(s.id) ?? []}
            onAdd={(title) => create.mutate({ title, status: s.name, project })}
          />
        ))}
      </div>
      <DragOverlay>{active && <Card task={active} overlay />}</DragOverlay>
    </DndContext>
  );
}
