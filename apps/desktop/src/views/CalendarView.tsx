import { useEffect, useMemo, useRef, useState } from "react";
import {
  addDays,
  addMinutes,
  addMonths,
  addWeeks,
  differenceInMinutes,
  endOfMonth,
  format,
  isSameDay,
  isSameMonth,
  parseISO,
  startOfDay,
  startOfMonth,
  startOfWeek,
} from "date-fns";
import { ChevronLeft, ChevronRight, GripVertical } from "lucide-react";
import { useUpdateTask } from "../api/hooks";
import type { Task } from "../api/types";
import { Button, IconButton } from "../components/ui";
import { PriorityIcon, StatusIcon } from "../components/TaskBits";
import { usePrefs } from "../store/prefs";
import { useUi } from "../store/ui";
import { cn, isClosed } from "../lib/format";

const HOUR = 46;
const SNAP = 15;
const DRAG_MIME = "application/x-tudoli-task";

interface Block {
  task: Task;
  start: Date;
  end: Date;
  col: number;
  cols: number;
}

function layoutDay(tasks: Task[], day: Date): Block[] {
  const blocks = tasks
    .filter((t) => t.scheduled_start && isSameDay(parseISO(t.scheduled_start), day))
    .map((t) => {
      const start = parseISO(t.scheduled_start!);
      const end = t.scheduled_end ? parseISO(t.scheduled_end) : addMinutes(start, t.estimate_min ?? 60);
      return { task: t, start, end: end > start ? end : addMinutes(start, 30), col: 0, cols: 1 };
    })
    .sort((a, b) => a.start.getTime() - b.start.getTime());
  // Greedy column assignment for overlapping blocks.
  let cluster: Block[] = [];
  let clusterEnd = 0;
  const flush = () => {
    const n = Math.max(1, ...cluster.map((b) => b.col + 1));
    cluster.forEach((b) => (b.cols = n));
    cluster = [];
  };
  for (const b of blocks) {
    if (b.start.getTime() >= clusterEnd) flush();
    const used = new Set(cluster.filter((c) => c.end > b.start).map((c) => c.col));
    let col = 0;
    while (used.has(col)) col++;
    b.col = col;
    cluster.push(b);
    clusterEnd = Math.max(clusterEnd, b.end.getTime());
  }
  flush();
  return blocks;
}

function toLocalInput(d: Date) {
  return d.toISOString();
}

export function CalendarView({ tasks }: { tasks: Task[] }) {
  const mode = useUi((s) => s.calendarMode);
  const anchorIso = useUi((s) => s.calendarAnchor);
  const setCalendar = useUi((s) => s.setCalendar);
  const weekStartsOn = usePrefs((s) => s.appearance.weekStartsOn);
  const anchor = parseISO(anchorIso);

  const shift = (dir: number) =>
    setCalendar({ anchor: (mode === "week" ? addWeeks(anchor, dir) : addMonths(anchor, dir)).toISOString() });

  const title =
    mode === "week"
      ? `${format(startOfWeek(anchor, { weekStartsOn }), "MMM d")} – ${format(addDays(startOfWeek(anchor, { weekStartsOn }), 6), "MMM d, yyyy")}`
      : format(anchor, "MMMM yyyy");

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 px-4 pb-2">
        <Button size="sm" variant="outline" onClick={() => setCalendar({ anchor: new Date().toISOString() })}>
          Today
        </Button>
        <IconButton label="Previous" onClick={() => shift(-1)}>
          <ChevronLeft size={16} />
        </IconButton>
        <IconButton label="Next" onClick={() => shift(1)}>
          <ChevronRight size={16} />
        </IconButton>
        <span className="text-[14px] font-semibold">{title}</span>
        <div className="ml-auto flex rounded-ui-sm bg-surface-2 p-0.5 text-[12px]">
          {(["week", "month"] as const).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => setCalendar({ mode: m })}
              className={cn("rounded-[calc(var(--radius)*0.5)] px-2.5 py-1 capitalize", mode === m ? "bg-surface text-fg shadow-sm" : "text-muted")}
            >
              {m}
            </button>
          ))}
        </div>
      </div>
      {mode === "week" ? <WeekView tasks={tasks} anchor={anchor} weekStartsOn={weekStartsOn} /> : <MonthView tasks={tasks} anchor={anchor} weekStartsOn={weekStartsOn} />}
    </div>
  );
}

function WeekView({ tasks, anchor, weekStartsOn }: { tasks: Task[]; anchor: Date; weekStartsOn: 0 | 1 }) {
  const update = useUpdateTask();
  const select = useUi((s) => s.select);
  const selected = useUi((s) => s.selected);
  const dayStartHour = usePrefs((s) => s.appearance.dayStartHour);
  const scroller = useRef<HTMLDivElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<{ ref: string; mode: "move" | "resize"; dayIdx: number; minutes: number; duration: number } | null>(null);
  const [now, setNow] = useState(new Date());
  const days = useMemo(() => {
    const start = startOfWeek(anchor, { weekStartsOn });
    return Array.from({ length: 7 }, (_, i) => addDays(start, i));
  }, [anchor, weekStartsOn]);

  useEffect(() => {
    scroller.current?.scrollTo({ top: Math.max(0, dayStartHour - 0.5) * HOUR });
  }, [dayStartHour]);
  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 60_000);
    return () => window.clearInterval(id);
  }, []);

  const unscheduled = tasks.filter((t) => !t.scheduled_start && !isClosed(t));

  /** Convert a pointer position to (day index, minutes since midnight), snapped. */
  const pointToSlot = (clientX: number, clientY: number) => {
    const rect = grid.current!.getBoundingClientRect();
    const colW = rect.width / 7;
    const dayIdx = Math.min(6, Math.max(0, Math.floor((clientX - rect.left) / colW)));
    const minutes = Math.min(24 * 60 - SNAP, Math.max(0, Math.round(((clientY - rect.top) / HOUR) * 60 / SNAP) * SNAP));
    return { dayIdx, minutes };
  };

  const startDrag = (e: React.PointerEvent, block: Block, mode: "move" | "resize") => {
    e.stopPropagation();
    e.preventDefault();
    const startSlot = pointToSlot(e.clientX, e.clientY);
    const startMin = block.start.getHours() * 60 + block.start.getMinutes();
    const dayIdx = days.findIndex((d) => isSameDay(d, block.start));
    const duration = differenceInMinutes(block.end, block.start);
    const offset = startSlot.minutes - startMin;
    let moved = false;
    let current = { ref: block.task.ref, mode, dayIdx, minutes: startMin, duration };
    setDrag(current);
    const onMove = (ev: PointerEvent) => {
      const slot = pointToSlot(ev.clientX, ev.clientY);
      moved = true;
      current =
        mode === "move"
          ? { ...current, dayIdx: slot.dayIdx, minutes: Math.max(0, Math.min(24 * 60 - duration, slot.minutes - offset)) }
          : { ...current, duration: Math.max(SNAP, slot.minutes - startMin + SNAP) };
      setDrag(current);
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      setDrag(null);
      if (!moved) {
        select(block.task.ref);
        return;
      }
      const start = addMinutes(startOfDay(days[current.dayIdx]), current.minutes);
      update.mutate({
        ref: block.task.ref,
        scheduled_start: toLocalInput(start),
        scheduled_end: toLocalInput(addMinutes(start, current.duration)),
      });
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const onDrop = (e: React.DragEvent) => {
    const ref = e.dataTransfer.getData(DRAG_MIME);
    if (!ref) return;
    e.preventDefault();
    const { dayIdx, minutes } = pointToSlot(e.clientX, e.clientY);
    const task = tasks.find((t) => t.ref === ref);
    const start = addMinutes(startOfDay(days[dayIdx]), minutes);
    update.mutate({ ref, scheduled_start: toLocalInput(start), scheduled_end: toLocalInput(addMinutes(start, task?.estimate_min ?? 60)) });
  };

  return (
    <div className="flex min-h-0 flex-1 border-t border-border">
      <div className="flex min-w-0 flex-1 flex-col">
        {/* day header + all-day lane */}
        <div className="flex overflow-hidden border-b border-border [scrollbar-gutter:stable]">
          <div className="w-14 shrink-0" />
          {days.map((d) => {
            const due = tasks.filter((t) => t.due_at && isSameDay(parseISO(t.due_at), d));
            const today = isSameDay(d, new Date());
            return (
              <div key={d.toISOString()} className="min-w-0 flex-1 border-l border-border/60 px-1.5 pt-1.5 pb-1">
                <div className="flex items-baseline gap-1.5 px-0.5">
                  <span className="text-[11px] uppercase tracking-wide text-muted">{format(d, "EEE")}</span>
                  <span className={cn("text-[15px] font-semibold", today && "flex h-6 w-6 items-center justify-center rounded-full bg-accent text-[13px] text-accent-fg")}>
                    {format(d, "d")}
                  </span>
                </div>
                <div className="mt-1 space-y-0.5">
                  {due.slice(0, 3).map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      draggable
                      onDragStart={(e) => e.dataTransfer.setData(DRAG_MIME, t.ref)}
                      onClick={() => select(t.ref)}
                      className={cn(
                        "flex w-full items-center gap-1 truncate rounded-[4px] bg-warning/12 px-1 py-0.5 text-left text-[11px] text-fg",
                        isClosed(t) && "opacity-50 line-through",
                        selected === t.ref && "ring-1 ring-accent",
                      )}
                      title={`Due: ${t.title}`}
                    >
                      <StatusIcon category={t.category} size={10} />
                      <span className="truncate">{t.title}</span>
                    </button>
                  ))}
                  {due.length > 3 && <div className="px-1 text-[10.5px] text-muted">+{due.length - 3} more</div>}
                </div>
              </div>
            );
          })}
        </div>
        <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto [scrollbar-gutter:stable]">
          <div className="relative flex" style={{ height: HOUR * 24 }}>
            <div className="w-14 shrink-0">
              {Array.from({ length: 24 }, (_, h) => (
                <div key={h} className="relative text-right text-[10.5px] text-muted" style={{ height: HOUR }}>
                  <span className="absolute -top-[7px] right-2">{h === 0 ? "" : `${String(h).padStart(2, "0")}:00`}</span>
                </div>
              ))}
            </div>
            <div ref={grid} className="relative flex flex-1" onDragOver={(e) => e.preventDefault()} onDrop={onDrop}>
              {days.map((d, dayIdx) => {
                const blocks = layoutDay(tasks, d);
                const isToday = isSameDay(d, now);
                return (
                  <div key={d.toISOString()} className={cn("relative min-w-0 flex-1 border-l border-border/60", isToday && "bg-accent/[0.03]")}>
                    {Array.from({ length: 24 }, (_, h) => (
                      <div key={h} className="border-b border-border/40" style={{ height: HOUR }} />
                    ))}
                    {isToday && (
                      <div className="pointer-events-none absolute right-0 left-0 z-20 border-t-2 border-danger" style={{ top: ((now.getHours() * 60 + now.getMinutes()) / 60) * HOUR }}>
                        <span className="absolute -top-[5px] -left-[4px] h-2 w-2 rounded-full bg-danger" />
                      </div>
                    )}
                    {blocks.map((b) => {
                      const dragging = drag?.ref === b.task.ref;
                      if (dragging && drag.mode === "move" && drag.dayIdx !== dayIdx) return null;
                      const minutes = dragging ? drag.minutes : b.start.getHours() * 60 + b.start.getMinutes();
                      const duration = dragging ? drag.duration : differenceInMinutes(b.end, b.start);
                      return (
                        <BlockView
                          key={b.task.id}
                          block={b}
                          top={(minutes / 60) * HOUR}
                          height={Math.max(18, (duration / 60) * HOUR - 2)}
                          label={`${format(addMinutes(startOfDay(d), minutes), "HH:mm")}–${format(addMinutes(startOfDay(d), minutes + duration), "HH:mm")}`}
                          selected={selected === b.task.ref}
                          dragging={dragging}
                          onPointerDown={(e, mode) => startDrag(e, b, mode)}
                        />
                      );
                    })}
                    {drag && drag.mode === "move" && drag.dayIdx === dayIdx && !blocks.some((b) => b.task.ref === drag.ref) && (
                      <div className="absolute right-1 left-1 rounded-ui-sm border-2 border-dashed border-accent bg-accent/10" style={{ top: (drag.minutes / 60) * HOUR, height: (drag.duration / 60) * HOUR }} />
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </div>
      <aside className="hidden w-[220px] shrink-0 flex-col border-l border-border bg-surface/50 lg:flex">
        <div className="px-3 pt-3 pb-2 text-[11px] font-semibold uppercase tracking-wider text-muted">Unscheduled · drag to plan</div>
        <div className="flex-1 space-y-1 overflow-y-auto px-2 pb-4">
          {unscheduled.map((t) => (
            <div
              key={t.id}
              draggable
              onDragStart={(e) => {
                e.dataTransfer.setData(DRAG_MIME, t.ref);
                e.dataTransfer.effectAllowed = "move";
              }}
              onClick={() => select(t.ref)}
              className={cn("group flex items-center gap-1.5 rounded-ui-sm border border-border bg-surface px-2 py-1.5 text-[12px]", selected === t.ref && "border-accent/60")}
            >
              <GripVertical size={12} className="shrink-0 text-muted/50 group-hover:text-muted" />
              {t.priority !== "none" && <PriorityIcon priority={t.priority} size={12} />}
              <span className="truncate">{t.title}</span>
            </div>
          ))}
          {unscheduled.length === 0 && <div className="px-2 py-4 text-[12px] text-muted">Everything is planned.</div>}
        </div>
      </aside>
    </div>
  );
}

function BlockView({
  block,
  top,
  height,
  label,
  selected,
  dragging,
  onPointerDown,
}: {
  block: Block;
  top: number;
  height: number;
  label: string;
  selected: boolean;
  dragging: boolean;
  onPointerDown: (e: React.PointerEvent, mode: "move" | "resize") => void;
}) {
  const t = block.task;
  const byAgent = !!t.claimed_by || t.assignee?.startsWith("agent:");
  const width = 100 / block.cols;
  return (
    <div
      onPointerDown={(e) => onPointerDown(e, "move")}
      className={cn(
        "absolute z-10 overflow-hidden rounded-ui-sm border-l-[3px] px-1.5 py-1 text-[11.5px] leading-tight select-none",
        byAgent ? "border-agent bg-agent/15" : "border-accent bg-accent/15",
        isClosed(t) && "opacity-50",
        selected && "ring-2 ring-accent/60",
        dragging && "z-30 shadow-lg opacity-90",
      )}
      style={{ top, height, left: `calc(${block.col * width}% + 2px)`, width: `calc(${width}% - 4px)` }}
    >
      <div className={cn("truncate font-medium", isClosed(t) && "line-through")}>{t.title}</div>
      {height > 30 && <div className="truncate text-[10.5px] text-muted">{label}</div>}
      <div onPointerDown={(e) => onPointerDown(e, "resize")} className="absolute right-0 bottom-0 left-0 h-1.5 cursor-ns-resize" />
    </div>
  );
}

function MonthView({ tasks, anchor, weekStartsOn }: { tasks: Task[]; anchor: Date; weekStartsOn: 0 | 1 }) {
  const update = useUpdateTask();
  const select = useUi((s) => s.select);
  const selected = useUi((s) => s.selected);
  const weeks = useMemo(() => {
    const start = startOfWeek(startOfMonth(anchor), { weekStartsOn });
    const end = endOfMonth(anchor);
    const out: Date[][] = [];
    for (let d = start; d <= end || out.length < 5; d = addDays(d, 7)) {
      out.push(Array.from({ length: 7 }, (_, i) => addDays(d, i)));
      if (out.length >= 6) break;
    }
    return out;
  }, [anchor, weekStartsOn]);

  const onDayOf = (t: Task) => (t.due_at ? parseISO(t.due_at) : t.scheduled_start ? parseISO(t.scheduled_start) : null);

  const drop = (e: React.DragEvent, day: Date) => {
    const ref = e.dataTransfer.getData(DRAG_MIME);
    const t = tasks.find((x) => x.ref === ref);
    if (!t) return;
    e.preventDefault();
    if (t.due_at) {
      const prev = parseISO(t.due_at);
      const due = t.due_all_day ? format(day, "yyyy-MM-dd") : `${format(day, "yyyy-MM-dd")} ${format(prev, "HH:mm")}`;
      update.mutate({ ref, due });
    } else if (t.scheduled_start) {
      const prev = parseISO(t.scheduled_start);
      const start = addMinutes(startOfDay(day), prev.getHours() * 60 + prev.getMinutes());
      update.mutate({ ref, scheduled_start: start.toISOString() });
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col border-t border-border">
      <div className="grid grid-cols-7 border-b border-border">
        {weeks[0].map((d) => (
          <div key={d.toISOString()} className="px-2 py-1.5 text-[11px] uppercase tracking-wide text-muted">
            {format(d, "EEE")}
          </div>
        ))}
      </div>
      <div className="grid min-h-0 flex-1 auto-rows-fr grid-cols-7">
        {weeks.flat().map((d) => {
          const items = tasks.filter((t) => {
            const when = onDayOf(t);
            return when && isSameDay(when, d);
          });
          const today = isSameDay(d, new Date());
          return (
            <div
              key={d.toISOString()}
              onDragOver={(e) => e.preventDefault()}
              onDrop={(e) => drop(e, d)}
              className={cn("min-h-0 overflow-hidden border-r border-b border-border/60 p-1", !isSameMonth(d, anchor) && "bg-surface-2/40")}
            >
              <div className={cn("mb-0.5 px-1 text-[12px]", today ? "font-bold text-accent" : isSameMonth(d, anchor) ? "text-fg" : "text-muted/60")}>{format(d, "d")}</div>
              <div className="space-y-0.5">
                {items.slice(0, 4).map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    draggable
                    onDragStart={(e) => e.dataTransfer.setData(DRAG_MIME, t.ref)}
                    onClick={() => select(t.ref)}
                    className={cn(
                      "flex w-full items-center gap-1 truncate rounded-[4px] px-1 py-0.5 text-left text-[11px]",
                      t.scheduled_start && !t.due_at ? "bg-accent/12" : "bg-surface-2",
                      isClosed(t) && "opacity-50 line-through",
                      selected === t.ref && "ring-1 ring-accent",
                    )}
                  >
                    <StatusIcon category={t.category} size={10} />
                    <span className="truncate">{t.title}</span>
                  </button>
                ))}
                {items.length > 4 && <div className="px-1 text-[10.5px] text-muted">+{items.length - 4} more</div>}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
