import { differenceInCalendarDays, format, isSameYear, parseISO } from "date-fns";
import type { Task } from "../api/types";

export function cn(...classes: (string | false | null | undefined)[]): string {
  return classes.filter(Boolean).join(" ");
}

export function relativeDay(date: Date, now = new Date()): string {
  const diff = differenceInCalendarDays(date, now);
  if (diff === 0) return "Today";
  if (diff === 1) return "Tomorrow";
  if (diff === -1) return "Yesterday";
  if (diff > 1 && diff < 7) return format(date, "EEEE");
  return isSameYear(date, now) ? format(date, "MMM d") : format(date, "MMM d, yyyy");
}

export function formatWhen(iso: string, allDay: boolean): string {
  const d = parseISO(iso);
  const day = relativeDay(d);
  return allDay ? day : `${day} ${format(d, "HH:mm")}`;
}

export function formatTimestamp(iso: string): string {
  const d = parseISO(iso);
  const day = relativeDay(d);
  return `${day} ${format(d, "HH:mm")}`;
}

export function isClosed(t: Pick<Task, "category">): boolean {
  return t.category === "done" || t.category === "cancelled";
}

export function isOverdue(t: Task, now = new Date()): boolean {
  if (!t.due_at || isClosed(t)) return false;
  const due = parseISO(t.due_at);
  return t.due_all_day ? differenceInCalendarDays(due, now) < 0 : due < now;
}

export function isDueToday(t: Task, now = new Date()): boolean {
  return !!t.due_at && differenceInCalendarDays(parseISO(t.due_at), now) === 0;
}

export function agentName(actor: string | null | undefined): string | null {
  if (!actor?.startsWith("agent:")) return null;
  const name = actor.slice(6);
  return name === "*" ? "any agent" : name;
}

export function actorLabel(actor: string): string {
  return agentName(actor) ?? (actor === "user" || actor === "me" ? "You" : actor);
}

const DAYS: Record<string, string> = { MO: "Mon", TU: "Tue", WE: "Wed", TH: "Thu", FR: "Fri", SA: "Sat", SU: "Sun" };

/** Human description of the RRULEs Tudoli produces (mirrors recurrence::describe). */
export function describeRecurrence(rule: string): string {
  const parts = Object.fromEntries(rule.split(";").map((p) => p.split("=") as [string, string]));
  const interval = Number(parts.INTERVAL ?? 1);
  if (parts.FREQ === "WEEKLY" && interval === 1 && parts.BYDAY) {
    if (parts.BYDAY === "MO,TU,WE,TH,FR") return "Every weekday";
    return "Every " + parts.BYDAY.split(",").map((d: string) => DAYS[d] ?? d).join(", ");
  }
  const unit = { DAILY: "day", WEEKLY: "week", MONTHLY: "month", YEARLY: "year", HOURLY: "hour" }[parts.FREQ as string];
  if (!unit) return rule;
  return interval === 1 ? `Every ${unit}` : `Every ${interval} ${unit}s`;
}

export function initials(name: string): string {
  return name
    .split(/[\s\-_.]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0]!.toUpperCase())
    .join("");
}

export function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
