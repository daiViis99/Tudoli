import { useState } from "react";
import { Archive, CalendarClock, Check, Flame, Plus, Repeat, Trash2 } from "lucide-react";
import { useCall, useHabits } from "../api/hooks";
import type { Habit, Cadence } from "../api/types";
import { Button, Empty, IconButton, Input } from "../components/ui";
import { cn } from "../lib/format";
import { useUi } from "../store/ui";

const DAYS = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] as const;
const SUGGESTIONS = ["Exercise", "Read", "Meditate", "Drink water", "Learn something", "Go for a walk"];

function useToggle() {
  const check = useCall<{ id: number; day?: string }, Habit>("check_habit");
  const uncheck = useCall<{ id: number; day?: string }, Habit>("uncheck_habit");
  return (h: Habit, day?: string) => {
    const done = day ? h.recent.find((d) => d.day === day)?.done : h.done_today;
    (done ? uncheck : check).mutate({ id: h.id, day });
  };
}

function rhythm(h: Habit): string {
  if (h.cadence === "daily") return "Every day";
  if (h.cadence === "weekly") return `${h.week_count}/${h.target} this week`;
  return h.days.map((d) => d.slice(0, 2).toUpperCase()).join(" ");
}

function CheckButton({ habit, size = 28 }: { habit: Habit; size?: number }) {
  const toggle = useToggle();
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={habit.done_today}
      aria-label={`${habit.name}: ${habit.done_today ? "done today" : "mark done today"}`}
      onClick={() => toggle(habit)}
      style={{ width: size, height: size, borderColor: habit.color ?? undefined, background: habit.done_today ? (habit.color ?? "var(--accent)") : undefined }}
      className={cn("flex shrink-0 items-center justify-center rounded-full border-2 transition-colors", habit.done_today ? "border-transparent text-white" : "border-border hover:border-accent")}
    >
      {habit.done_today && <Check size={size * 0.55} strokeWidth={3} />}
    </button>
  );
}

function Streak({ habit }: { habit: Habit }) {
  const unit = habit.cadence === "weekly" ? "wk" : "d";
  return (
    <span className={cn("flex items-center gap-1 text-[12px] tabular-nums", habit.streak > 0 ? "text-warning" : "text-muted")} title={`Best streak: ${habit.best_streak} ${unit}`}>
      <Flame size={13} />
      {habit.streak}
      {unit}
    </span>
  );
}

function HabitRow({ habit }: { habit: Habit }) {
  const toggle = useToggle();
  const patch = useCall<{ id: number; archived: boolean }, Habit>("update_habit");
  const remove = useCall<{ id: number }>("delete_habit", { success: () => "Habit deleted" });
  return (
    <div className="group flex items-center gap-3 border-b border-border/60 px-4 py-3">
      <CheckButton habit={habit} />
      <div className="min-w-0 flex-1">
        <div className={cn("truncate text-[14px] font-medium", habit.done_today && "text-muted line-through")}>{habit.name}</div>
        <div className="text-[12px] text-muted">{rhythm(habit)}</div>
      </div>
      <div className="hidden items-center gap-[3px] sm:flex" aria-label="Last 14 days">
        {habit.recent.map((d) => (
          <button
            key={d.day}
            type="button"
            title={`${d.day}${d.done ? " — done" : ""}`}
            aria-label={`${d.day}: ${d.done ? "done" : "not done"}`}
            onClick={() => d.day <= habit.today && toggle(habit, d.day)}
            style={d.done ? { background: habit.color ?? "var(--accent)" } : undefined}
            className={cn("h-4 w-4 rounded-[4px]", d.done ? "" : d.scheduled ? "bg-surface-2 hover:bg-border" : "bg-transparent ring-1 ring-inset ring-border/50", d.day === habit.today && "outline outline-1 outline-offset-1 outline-accent/50")}
          />
        ))}
      </div>
      <Streak habit={habit} />
      <div className="flex opacity-0 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
        <IconButton label="Archive habit" onClick={() => patch.mutate({ id: habit.id, archived: true })}>
          <Archive size={14} />
        </IconButton>
        <IconButton label="Delete habit" onClick={() => window.confirm(`Delete "${habit.name}" and its history?`) && remove.mutate({ id: habit.id })}>
          <Trash2 size={14} />
        </IconButton>
      </div>
    </div>
  );
}

function AddHabit() {
  const [name, setName] = useState("");
  const [cadence, setCadence] = useState<Cadence>("daily");
  const [days, setDays] = useState<string[]>(["mon", "wed", "fri"]);
  const [target, setTarget] = useState(3);
  const create = useCall<object, Habit>("create_habit");
  const submit = () => {
    if (!name.trim()) return;
    create.mutate(
      { name: name.trim(), cadence, days: cadence === "days" ? days : undefined, target: cadence === "weekly" ? target : undefined },
      { onSuccess: () => setName("") },
    );
  };
  return (
    <div className="space-y-2 border-b border-border px-4 py-3">
      <div className="flex gap-2">
        <Input value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && submit()} placeholder="New habit, e.g. Read 20 pages" aria-label="New habit" />
        <select value={cadence} onChange={(e) => setCadence(e.target.value as Cadence)} aria-label="How often" className="h-8 rounded-ui-sm border border-border bg-surface px-2 text-[13px]">
          <option value="daily">Every day</option>
          <option value="days">Certain weekdays</option>
          <option value="weekly">N times a week</option>
        </select>
        <Button variant="primary" icon={<Plus size={13} />} disabled={!name.trim()} onClick={submit}>
          Add
        </Button>
      </div>
      {cadence === "days" && (
        <div className="flex gap-1" role="group" aria-label="Weekdays">
          {DAYS.map((d) => (
            <button
              key={d}
              type="button"
              aria-pressed={days.includes(d)}
              onClick={() => setDays(days.includes(d) ? days.filter((x) => x !== d) : [...days, d])}
              className={cn("h-7 w-10 rounded-ui-sm text-[12px] capitalize", days.includes(d) ? "bg-accent text-white" : "bg-surface-2 text-muted hover:text-fg")}
            >
              {d}
            </button>
          ))}
        </div>
      )}
      {cadence === "weekly" && (
        <label className="flex items-center gap-2 text-[12.5px] text-muted">
          Times per week
          <input type="number" min={1} max={7} value={target} onChange={(e) => setTarget(Math.min(7, Math.max(1, Number(e.target.value) || 1)))} className="h-7 w-14 rounded border border-border bg-bg px-2 text-fg" />
        </label>
      )}
    </div>
  );
}

export function HabitsView() {
  const { data: habits = [], isLoading } = useHabits();
  const create = useCall<object, Habit>("create_habit");
  const due = habits.filter((h) => h.due_today).length;
  return (
    <div>
      <AddHabit />
      {habits.length > 0 && (
        <div className="px-4 py-2 text-[12px] text-muted">{due === 0 ? "All done for today 🎉" : `${due} to do today`}</div>
      )}
      {habits.map((h) => (
        <HabitRow key={h.id} habit={h} />
      ))}
      {!isLoading && habits.length === 0 && (
        <Empty icon={<Repeat size={36} />} title="Build a routine" hint="Habits are things you want to do regularly — not one-off tasks. Tick them off each day and watch the streak grow.">
          <div className="mt-2 flex max-w-md flex-wrap justify-center gap-2">
            {SUGGESTIONS.map((s) => (
              <button key={s} type="button" onClick={() => create.mutate({ name: s })} className="rounded-full border border-border px-3 py-1 text-[12.5px] hover:bg-surface-2">
                + {s}
              </button>
            ))}
          </div>
        </Empty>
      )}
    </div>
  );
}

/** Plan-my-day button and the habits still to do today, shown above the Today list. */
export function HabitStrip() {
  const { data: habits = [] } = useHabits();
  const setNav = useUi((s) => s.setNav);
  const openDayPlan = useUi((s) => s.openDayPlan);
  const due = habits.filter((h) => h.due_today);
  return (
    <div className="flex flex-wrap items-center gap-2 border-b border-border px-4 py-2.5" aria-label="Habits for today">
      <Button size="sm" variant="outline" icon={<CalendarClock size={13} />} onClick={() => openDayPlan("today")}>
        Plan my day
      </Button>
      {habits.length > 0 && (
        <button type="button" onClick={() => setNav({ kind: "habits" })} className="ml-2 flex items-center gap-1 text-[12px] font-medium text-muted hover:text-fg">
          <Repeat size={12} /> Habits
        </button>
      )}
      {due.map((h) => (
        <div key={h.id} className="flex items-center gap-1.5 rounded-full border border-border py-0.5 pl-1 pr-2.5 text-[12.5px]">
          <CheckButton habit={h} size={18} />
          {h.name}
          {h.streak > 0 && <span className="text-[11px] text-warning">🔥{h.streak}</span>}
        </div>
      ))}
    </div>
  );
}
