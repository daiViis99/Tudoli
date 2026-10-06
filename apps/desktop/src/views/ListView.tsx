import { useEffect, useMemo, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { differenceInCalendarDays, parseISO } from "date-fns";
import { useToggleDone } from "../api/hooks";
import { PRIORITIES, type Status, type Task } from "../api/types";
import { TaskRow } from "../components/TaskRow";
import { PRIORITY_LABEL, PriorityIcon, StatusIcon } from "../components/TaskBits";
import { useUi, type GroupBy } from "../store/ui";
import { isOverdue } from "../lib/format";

interface Group {
  key: string;
  label: string;
  icon?: React.ReactNode;
  tasks: Task[];
}

function dueBucket(t: Task): [number, string] {
  if (!t.due_at) return [5, "No date"];
  if (isOverdue(t)) return [0, "Overdue"];
  const d = differenceInCalendarDays(parseISO(t.due_at), new Date());
  if (d <= 0) return [1, "Today"];
  if (d === 1) return [2, "Tomorrow"];
  if (d < 7) return [3, "Next 7 days"];
  return [4, "Later"];
}

export function groupTasks(tasks: Task[], groupBy: GroupBy, statuses: Status[]): Group[] {
  if (groupBy === "none") return [{ key: "all", label: "", tasks }];
  const map = new Map<string, Group & { order: number }>();
  const add = (key: string, label: string, order: number, t: Task, icon?: React.ReactNode) => {
    const g = map.get(key) ?? { key, label, order, tasks: [], icon };
    g.tasks.push(t);
    map.set(key, g);
  };
  for (const t of tasks) {
    switch (groupBy) {
      case "status": {
        const s = statuses.find((x) => x.id === t.status_id);
        add(`s${t.status_id}`, t.status, s?.position ?? 99, t, <StatusIcon category={t.category} color={s?.color} size={14} />);
        break;
      }
      case "priority":
        add(t.priority, PRIORITY_LABEL[t.priority], PRIORITIES.indexOf(t.priority), t, <PriorityIcon priority={t.priority} />);
        break;
      case "project":
        add(t.project_key, t.project_key, t.project_key === "INBOX" ? -1 : 0, t);
        break;
      case "due": {
        const [order, label] = dueBucket(t);
        add(label, label, order, t);
        break;
      }
    }
  }
  return [...map.values()].sort((a, b) => a.order - b.order || a.label.localeCompare(b.label));
}

/** Order tasks so subtasks follow their parent (when the parent is in the list). */
function asTree(tasks: Task[]): { task: Task; depth: number }[] {
  const ids = new Set(tasks.map((t) => t.id));
  const children = new Map<number, Task[]>();
  const roots: Task[] = [];
  for (const t of tasks) {
    if (t.parent_id && ids.has(t.parent_id)) children.set(t.parent_id, [...(children.get(t.parent_id) ?? []), t]);
    else roots.push(t);
  }
  const out: { task: Task; depth: number }[] = [];
  const walk = (t: Task, depth: number) => {
    out.push({ task: t, depth });
    for (const c of children.get(t.id) ?? []) walk(c, depth + 1);
  };
  roots.forEach((t) => walk(t, 0));
  return out;
}

export function ListView({ tasks, statuses, groupBy, showProject }: { tasks: Task[]; statuses: Status[]; groupBy: GroupBy; showProject?: boolean }) {
  const toggle = useToggleDone();
  const setVisible = useUi((s) => s.setVisible);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const groups = useMemo(() => groupTasks(tasks, groupBy, statuses), [tasks, groupBy, statuses]);
  const rows = useMemo(
    () => groups.map((g) => ({ group: g, rows: asTree(g.tasks) })),
    [groups],
  );

  useEffect(() => {
    setVisible(rows.flatMap((g) => (collapsed.has(g.group.key) ? [] : g.rows.map((r) => r.task.ref))));
  }, [rows, collapsed, setVisible]);

  const statusOf = (t: Task) => statuses.find((s) => s.id === t.status_id);

  return (
    <div role="grid" aria-label="Tasks" className="pb-24">
      {rows.map(({ group, rows }) => (
        <div key={group.key}>
          {group.label && (
            <button
              type="button"
              onClick={() =>
                setCollapsed((c) => {
                  const n = new Set(c);
                  if (n.has(group.key)) n.delete(group.key);
                  else n.add(group.key);
                  return n;
                })
              }
              className="sticky top-0 z-10 flex h-9 w-full items-center gap-2 border-b border-border/60 bg-bg/95 px-3 text-left text-[12px] font-semibold text-muted backdrop-blur"
            >
              {collapsed.has(group.key) ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
              {group.icon}
              <span className="text-fg">{group.label}</span>
              <span className="font-normal">{group.tasks.length}</span>
            </button>
          )}
          {!collapsed.has(group.key) &&
            rows.map(({ task, depth }) => (
              <TaskRow key={task.id} task={task} depth={depth} status={statusOf(task)} showProject={showProject} onToggle={toggle} />
            ))}
        </div>
      ))}
    </div>
  );
}
