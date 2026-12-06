import { useEffect, useRef, useState } from "react";
import {
  AlarmClock,
  Bot,
  CalendarRange,
  CircleDot,
  Copy,
  ExternalLink,
  FolderGit2,
  Gauge,
  Hash,
  History,
  Lock,
  Link2,
  MoreHorizontal,
  Play,
  Plus,
  Repeat,
  Timer,
  Trash2,
  User,
  X,
} from "lucide-react";
import { addMinutes, differenceInMinutes, parseISO } from "date-fns";
import { call } from "../api/client";
import { invalidateAll, useAgents, useCreateTask, useFields, useProjects, useStatuses, useTask, useToggleDone, useUpdateTask } from "../api/hooks";
import { PRIORITIES, type ExternalLink as ExtLink, type FieldDef, type Priority, type TaskDetail as Detail, type TaskPatch } from "../api/types";
import { useQuery } from "@tanstack/react-query";
import { queryClient } from "../lib/queryClient";
import { toast } from "../store/toast";
import { useUi } from "../store/ui";
import { actorLabel, agentName, cn, describeRecurrence, errorMessage, formatTimestamp, formatWhen } from "../lib/format";
import { DateField, InlineText, PropRow } from "./Fields";
import { Markdown, openExternal } from "./Markdown";
import { AgentBadge, PRIORITY_LABEL, PriorityIcon, StatusIcon, TagChip, TaskCheck } from "./TaskBits";
import { Button, IconButton, MenuItem, Popover, Section, usePopover } from "./ui";

const REPEAT_PRESETS = ["daily", "weekdays", "weekly", "every 2 weeks", "monthly", "yearly"];

export function TaskDetailPanel() {
  const selected = useUi((s) => s.selected);
  const select = useUi((s) => s.select);
  const { data: task, error } = useTask(selected);

  useEffect(() => {
    // The task disappeared (deleted by an agent, or a stale selection).
    if (error && selected) select(null);
  }, [error, selected, select]);

  if (!selected || !task) return null;
  return (
    <aside className="animate-in flex h-full w-[min(440px,42vw)] shrink-0 flex-col border-l border-border bg-surface" aria-label={`Task ${task.ref}`}>
      <DetailBody key={task.id} task={task} />
    </aside>
  );
}

function DetailBody({ task }: { task: Detail }) {
  const select = useUi((s) => s.select);
  const titleFocus = useUi((s) => s.titleFocus);
  const update = useUpdateTask();
  const toggle = useToggleDone();
  const { data: statuses = [] } = useStatuses(task.project_key);
  const { data: projects = [] } = useProjects();
  const { data: agents = [] } = useAgents();
  const { data: fields = [] } = useFields(task.project_key);
  const [title, setTitle] = useState(task.title);
  const [editingDesc, setEditingDesc] = useState(false);
  const [desc, setDesc] = useState(task.description);
  const titleRef = useRef<HTMLTextAreaElement>(null);
  const more = usePopover();
  const prio = usePopover();
  const assign = usePopover();

  useEffect(() => setTitle(task.title), [task.title]);
  useEffect(() => {
    if (!editingDesc) setDesc(task.description);
  }, [task.description, editingDesc]);
  useEffect(() => {
    if (titleFocus) titleRef.current?.focus();
  }, [titleFocus]);
  useEffect(() => {
    const el = titleRef.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = `${el.scrollHeight}px`;
    }
  }, [title]);

  const patch = (p: TaskPatch) => update.mutate({ ref: task.ref, ...p });
  const status = statuses.find((s) => s.id === task.status_id);
  const duration = task.scheduled_start && task.scheduled_end ? differenceInMinutes(parseISO(task.scheduled_end), parseISO(task.scheduled_start)) : null;

  const copy = (text: string, what: string) => {
    navigator.clipboard?.writeText(text).then(() => toast(`Copied ${what}`, "success"));
  };

  const del = async () => {
    more.close();
    if (!window.confirm(`Delete ${task.ref} “${task.title}”${task.subtasks.length ? ` and its ${task.subtasks.length} subtasks` : ""}?`)) return;
    try {
      await call("delete_task", { ref: task.ref });
      select(null);
      toast(`Deleted ${task.ref}`);
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      await invalidateAll(queryClient);
    }
  };

  const assigneeLabel = task.assignee ? (task.assignee === "me" ? "You" : agentName(task.assignee)) : "Unassigned";

  return (
    <>
      <div className="flex h-12 shrink-0 items-center gap-2 border-b border-border px-4">
        <button type="button" onClick={() => copy(task.ref, task.ref)} className="font-mono text-[12px] text-muted hover:text-fg" title="Copy reference">
          {task.ref}
        </button>
        {task.parent && (
          <>
            <span className="text-muted/50">/</span>
            <button type="button" onClick={() => select(task.parent!.ref)} className="truncate text-[12px] text-muted hover:text-fg">
              {task.parent.title}
            </button>
          </>
        )}
        <div className="ml-auto flex items-center gap-0.5">
          {task.category !== "done" && task.category !== "cancelled" && <RunWithAgent task={task} />}
          <IconButton label="More" onClick={(e) => more.toggle(e.currentTarget)}>
            <MoreHorizontal size={16} />
          </IconButton>
          <IconButton label="Close (Esc)" onClick={() => select(null)}>
            <X size={16} />
          </IconButton>
        </div>
        <Popover anchor={more.anchor} open={more.open} onClose={more.close} align="end" width={240}>
          <MenuItem icon={<Copy size={13} />} onClick={() => (copy(`tudoli show ${task.ref}`, "CLI command"), more.close())}>
            Copy CLI command
          </MenuItem>
          <MenuItem icon={<Bot size={13} />} onClick={() => (copy(`Work on Tudoli task ${task.ref}: ${task.title}. Run \`tudoli show ${task.ref}\` for details, claim it with \`tudoli claim ${task.ref}\`, comment your progress and mark it done when finished.`, "agent prompt"), more.close())}>
            Copy prompt for an agent
          </MenuItem>
          <MenuItem icon={<Copy size={13} />} onClick={() => (copy(`[${task.ref}] ${task.title}`, "title"), more.close())}>
            Copy title with ref
          </MenuItem>
          <MenuItem danger icon={<Trash2 size={13} />} onClick={del}>
            Delete task
          </MenuItem>
        </Popover>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-5 pt-4 pb-10">
        <div className="flex items-start gap-2.5">
          <span className="mt-[5px]">
            <TaskCheck task={task} status={status} onToggle={() => toggle(task)} />
          </span>
          <textarea
            ref={titleRef}
            rows={1}
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={() => title.trim() && title !== task.title && patch({ title: title.trim() })}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                (e.target as HTMLTextAreaElement).blur();
              }
              if (e.key === "Escape") {
                setTitle(task.title);
                (e.target as HTMLTextAreaElement).blur();
              }
            }}
            aria-label="Title"
            className={cn("w-full resize-none overflow-hidden bg-transparent text-[18px] leading-snug font-semibold outline-none", (task.category === "done" || task.category === "cancelled") && "text-muted line-through")}
          />
        </div>
        {(task.claimed_by || task.created_by.startsWith("agent:")) && (
          <div className="mt-2 flex flex-wrap items-center gap-2 pl-8 text-[12px] text-muted">
            {task.claimed_by && (
              <span className="inline-flex items-center gap-1.5">
                <AgentBadge actor={task.claimed_by} claimed /> working on this since {formatTimestamp(task.claimed_at!)}
                <button type="button" className="text-accent hover:underline" onClick={() => call("release_task", { ref: task.ref }).then(() => invalidateAll(queryClient))}>
                  release
                </button>
              </span>
            )}
            {task.created_by.startsWith("agent:") && <span>Created by {actorLabel(task.created_by)}</span>}
          </div>
        )}

        <div className="mt-4 space-y-0.5">
          <PropRow label="Status" icon={<CircleDot size={13} />}>
            <div className="flex items-center gap-1.5 pl-2">
              <StatusIcon category={task.category} color={status?.color} size={14} />
              <select
                aria-label="Status"
                value={task.status}
                onChange={(e) => patch({ status: e.target.value })}
                className="h-7 rounded-ui-sm bg-transparent pr-1 text-[13px] outline-none hover:bg-surface-2"
              >
                {statuses.map((s) => (
                  <option key={s.id} value={s.name}>
                    {s.name}
                  </option>
                ))}
              </select>
            </div>
          </PropRow>
          <PropRow label="Priority" icon={<Gauge size={13} />}>
            <button type="button" onClick={(e) => prio.toggle(e.currentTarget)} className="flex h-7 items-center gap-1.5 rounded-ui-sm px-2 text-[13px] hover:bg-surface-2">
              <PriorityIcon priority={task.priority} />
              <span className={cn(task.priority === "none" && "text-muted")}>{PRIORITY_LABEL[task.priority]}</span>
            </button>
            <Popover anchor={prio.anchor} open={prio.open} onClose={prio.close}>
              {PRIORITIES.map((p: Priority, i) => (
                <MenuItem key={p} active={task.priority === p} icon={<PriorityIcon priority={p} />} hint={p === "none" ? "0" : String(i + 1)} onClick={() => (patch({ priority: p }), prio.close())}>
                  {PRIORITY_LABEL[p]}
                </MenuItem>
              ))}
            </Popover>
          </PropRow>
          <PropRow label="Due" icon={<AlarmClock size={13} />}>
            <DateField value={task.due_at} allDay={task.due_all_day} onChange={(due) => patch({ due })} placeholder="No due date" />
          </PropRow>
          <PropRow label="Time block" icon={<CalendarRange size={13} />}>
            <DateField
              value={task.scheduled_start}
              onChange={async (start) => {
                if (!start) return patch({ scheduled_start: null, scheduled_end: null });
                try {
                  const d = await call<{ at: string }>("parse_date", { text: start });
                  const end = addMinutes(parseISO(d.at), duration ?? task.estimate_min ?? 60).toISOString();
                  patch({ scheduled_start: d.at, scheduled_end: end });
                } catch (e) {
                  toast(errorMessage(e), "error");
                }
              }}
              placeholder="Not scheduled"
            />
            {task.scheduled_start && (
              <select
                aria-label="Duration"
                value={duration ?? 60}
                onChange={(e) => patch({ scheduled_end: addMinutes(parseISO(task.scheduled_start!), Number(e.target.value)).toISOString() })}
                className="ml-1 h-7 rounded-ui-sm bg-transparent text-[12.5px] text-muted outline-none hover:bg-surface-2"
              >
                {[15, 30, 45, 60, 90, 120, 180, 240, 480].concat(duration && ![15, 30, 45, 60, 90, 120, 180, 240, 480].includes(duration) ? [duration] : []).map((m) => (
                  <option key={m} value={m}>
                    {m < 60 ? `${m} min` : `${m / 60} h`}
                  </option>
                ))}
              </select>
            )}
          </PropRow>
          <PropRow label="Repeat" icon={<Repeat size={13} />}>
            <select
              aria-label="Repeat"
              value={task.recurrence ?? ""}
              onChange={async (e) => {
                const v = e.target.value;
                if (v === "__custom") {
                  const rule = window.prompt("Repeat rule (e.g. every mon,thu · every 3 days · FREQ=MONTHLY;BYMONTHDAY=1)");
                  if (rule) patch({ recurrence: rule });
                } else patch({ recurrence: v || null });
              }}
              className="h-7 rounded-ui-sm bg-transparent px-2 text-[13px] outline-none hover:bg-surface-2"
            >
              <option value="">Does not repeat</option>
              {task.recurrence && <option value={task.recurrence}>{describeRecurrence(task.recurrence)}</option>}
              {REPEAT_PRESETS.map((p) => (
                <option key={p} value={p}>
                  {p[0].toUpperCase() + p.slice(1)}
                </option>
              ))}
              <option value="__custom">Custom…</option>
            </select>
          </PropRow>
          <PropRow label="Assignee" icon={task.assignee?.startsWith("agent:") ? <Bot size={13} /> : <User size={13} />}>
            <button type="button" onClick={(e) => assign.toggle(e.currentTarget)} className={cn("flex h-7 items-center gap-1.5 rounded-ui-sm px-2 text-[13px] hover:bg-surface-2", !task.assignee && "text-muted", task.assignee?.startsWith("agent:") && "text-agent")}>
              {assigneeLabel}
            </button>
            <Popover anchor={assign.anchor} open={assign.open} onClose={assign.close}>
              <MenuItem icon={<X size={13} />} active={!task.assignee} onClick={() => (patch({ assignee: null }), assign.close())}>
                Unassigned
              </MenuItem>
              <MenuItem icon={<User size={13} />} active={task.assignee === "me"} onClick={() => (patch({ assignee: "me" }), assign.close())}>
                Me
              </MenuItem>
              <MenuItem icon={<Bot size={13} />} active={task.assignee === "agent:*"} hint="A" onClick={() => (patch({ assignee: "agent:*" }), assign.close())}>
                Any agent (queue)
              </MenuItem>
              {agents.map((a) => (
                <MenuItem key={a.name} icon={<Bot size={13} />} active={task.assignee === `agent:${a.name}`} onClick={() => (patch({ assignee: `agent:${a.name}` }), assign.close())}>
                  {a.name}
                </MenuItem>
              ))}
            </Popover>
          </PropRow>
          <PropRow label="Project" icon={<FolderGit2 size={13} />}>
            <select
              aria-label="Project"
              value={task.project_key}
              onChange={(e) => patch({ project: e.target.value })}
              className="h-7 rounded-ui-sm bg-transparent px-2 text-[13px] outline-none hover:bg-surface-2"
            >
              {projects.map((p) => (
                <option key={p.id} value={p.key}>
                  {p.name}
                </option>
              ))}
            </select>
          </PropRow>
          <PropRow label="Estimate" icon={<Timer size={13} />}>
            <InlineText
              type="number"
              value={task.estimate_min?.toString() ?? ""}
              placeholder="minutes"
              onCommit={(v) => patch({ estimate_min: v ? Math.max(0, Number(v)) : null })}
              className="w-28"
            />
          </PropRow>
          <PropRow label="Tags" icon={<Hash size={13} />}>
            <TagEditor tags={task.tags} onChange={(tags) => patch({ tags })} />
          </PropRow>
          {fields.map((f) => (
            <CustomField key={f.id} def={f} value={task.fields[f.name]} onChange={(v) => patch({ fields: { [f.name]: v } })} />
          ))}
        </div>

        <div className="mt-6">
          <Section
            title="Description"
            actions={
              !editingDesc && (
                <button type="button" onClick={() => setEditingDesc(true)} className="text-[12px] text-muted hover:text-fg">
                  Edit
                </button>
              )
            }
          >
            {editingDesc ? (
              <div>
                <textarea
                  autoFocus
                  value={desc}
                  onChange={(e) => setDesc(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
                      patch({ description: desc });
                      setEditingDesc(false);
                    }
                    if (e.key === "Escape") {
                      e.stopPropagation();
                      setDesc(task.description);
                      setEditingDesc(false);
                    }
                  }}
                  placeholder="Markdown supported — context, acceptance criteria, links…"
                  className="min-h-[140px] w-full resize-y rounded-ui border border-border bg-bg p-3 font-mono text-[12.5px] leading-relaxed outline-none focus:border-accent/50"
                />
                <div className="mt-1.5 flex justify-end gap-1.5">
                  <Button size="sm" variant="ghost" onClick={() => (setDesc(task.description), setEditingDesc(false))}>
                    Cancel
                  </Button>
                  <Button size="sm" variant="primary" onClick={() => (patch({ description: desc }), setEditingDesc(false))}>
                    Save
                  </Button>
                </div>
              </div>
            ) : task.description.trim() ? (
              <div onDoubleClick={() => setEditingDesc(true)}>
                <Markdown>{task.description}</Markdown>
              </div>
            ) : (
              <button type="button" onClick={() => setEditingDesc(true)} className="text-[13px] text-muted/70 hover:text-muted">
                Add a description…
              </button>
            )}
          </Section>
        </div>

        <ProofroomLinks taskRef={task.ref} />
        <Subtasks task={task} />
        <Dependencies task={task} />
        <Links task={task} onChange={(links) => patch({ links })} />
        <Reminders task={task} />
        <Comments task={task} />
        <HistoryList task={task} />
      </div>
    </>
  );
}

function TagEditor({ tags, onChange }: { tags: string[]; onChange: (t: string[]) => void }) {
  const [text, setText] = useState("");
  return (
    <div className="flex min-h-7 flex-wrap items-center gap-1 px-2">
      {tags.map((t) => (
        <TagChip key={t} name={t} onRemove={() => onChange(tags.filter((x) => x !== t))} />
      ))}
      <input
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          const v = text.trim().replace(/^#/, "");
          if ((e.key === "Enter" || e.key === "," || e.key === " ") && v) {
            e.preventDefault();
            if (!tags.some((t) => t.toLowerCase() === v.toLowerCase())) onChange([...tags, v]);
            setText("");
          }
          if (e.key === "Backspace" && !text && tags.length) onChange(tags.slice(0, -1));
        }}
        placeholder={tags.length ? "" : "Add tags…"}
        aria-label="Add tag"
        className="h-6 min-w-[60px] flex-1 bg-transparent text-[12.5px] outline-none placeholder:text-muted/70"
      />
    </div>
  );
}

function CustomField({ def, value, onChange }: { def: FieldDef; value: unknown; onChange: (v: unknown) => void }) {
  let input: React.ReactNode;
  switch (def.kind) {
    case "bool":
      input = <input type="checkbox" checked={value === true} onChange={(e) => onChange(e.target.checked)} className="ml-2 h-4 w-4 accent-[var(--accent)]" />;
      break;
    case "select":
      input = (
        <select value={(value as string) ?? ""} onChange={(e) => onChange(e.target.value || null)} className="h-7 rounded-ui-sm bg-transparent px-2 text-[13px] outline-none hover:bg-surface-2">
          <option value="">—</option>
          {def.options.map((o) => (
            <option key={o} value={o}>
              {o}
            </option>
          ))}
        </select>
      );
      break;
    case "date":
      input = <DateField value={value ? new Date(value as string).toISOString() : null} allDay onChange={(v) => onChange(v)} placeholder="—" />;
      break;
    case "url":
      input = (
        <div className="flex w-full items-center">
          <InlineText value={(value as string) ?? ""} onCommit={(v) => onChange(v || null)} placeholder="https://…" />
          {typeof value === "string" && value && (
            <IconButton label="Open" onClick={() => openExternal(value)}>
              <ExternalLink size={13} />
            </IconButton>
          )}
        </div>
      );
      break;
    default:
      input = (
        <InlineText
          type={def.kind === "number" ? "number" : "text"}
          value={value === undefined || value === null ? "" : String(value)}
          onCommit={(v) => onChange(v === "" ? null : def.kind === "number" ? Number(v) : v)}
          placeholder="—"
        />
      );
  }
  return (
    <PropRow label={def.name} icon={<span className="w-[13px] text-center text-[10px]">◆</span>}>
      {input}
    </PropRow>
  );
}

function Subtasks({ task }: { task: Detail }) {
  const create = useCreateTask();
  const toggle = useToggleDone();
  const select = useUi((s) => s.select);
  const [text, setText] = useState("");
  return (
    <div className="mt-6">
      <Section title={`Subtasks${task.subtasks.length ? ` · ${task.subtasks.filter((s) => s.category === "done").length}/${task.subtasks.length}` : ""}`}>
        <div className="space-y-px">
          {task.subtasks.map((s) => (
            <div key={s.id} className="group flex h-8 items-center gap-2 rounded-ui-sm px-1.5 hover:bg-surface-2">
              <TaskCheck task={s} onToggle={() => toggle(s)} />
              <button type="button" onClick={() => select(s.ref)} className={cn("flex-1 truncate text-left text-[13px]", s.category === "done" && "text-muted line-through")}>
                {s.title}
              </button>
              {s.claimed_by && <AgentBadge actor={s.claimed_by} claimed compact />}
              <span className="font-mono text-[10.5px] text-muted/70">{s.ref}</span>
            </div>
          ))}
          <div className="flex h-8 items-center gap-2 px-1.5">
            <Plus size={14} className="text-muted" />
            <input
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && text.trim()) {
                  create.mutate({ title: text.trim(), parent: task.ref });
                  setText("");
                }
              }}
              placeholder="Add subtask"
              className="flex-1 bg-transparent text-[13px] outline-none placeholder:text-muted/70"
            />
          </div>
        </div>
      </Section>
    </div>
  );
}

const PROOFROOM_STATE: Record<string, string> = {
  new: "Not started",
  in_progress: "In progress",
  in_review: "Waiting for your review",
  returned: "Returned to the agent",
  approved: "Approved",
  in_game: "Approved · in the game",
  cancelled: "Cancelled",
};

/** Review state of the task's game assets in Proofroom (kept up to date by the sync). */
function ProofroomLinks({ taskRef }: { taskRef: string }) {
  const { data } = useQuery({
    queryKey: ["tudoli", "external-links", taskRef],
    queryFn: () => call<ExtLink[]>("list_external_links", { ref: taskRef, system: "proofroom" }),
  });
  if (!data?.length) return null;
  return (
    <div className="mt-6 space-y-1.5">
      {data.map((l) => {
        const [status, version, verdict] = l.state.split("|");
        const label = verdict === "returned" && status !== "returned" ? "Returned — being fixed" : (PROOFROOM_STATE[status] ?? status);
        return (
          <div key={l.external_id} className="flex items-center gap-3 rounded-ui border border-border px-3 py-2 text-[12.5px]">
            <span className="shrink-0 rounded bg-surface-2 px-1.5 py-0.5 text-[11px] font-medium text-muted">Proofroom</span>
            <div className="min-w-0 flex-1">
              <div className="truncate">
                {l.title} {version && <span className="text-muted">v{version}</span>}
              </div>
              <div className={cn("truncate text-[12px]", status === "in_review" ? "text-accent" : "text-muted")}>{label}</div>
            </div>
            {l.url && (
              <Button size="sm" variant="outline" className="shrink-0" onClick={() => openExternal(l.url!)}>
                Open in Proofroom
              </Button>
            )}
          </div>
        );
      })}
    </div>
  );
}

function Links({ task, onChange }: { task: Detail; onChange: (l: string[]) => void }) {
  const [text, setText] = useState("");
  return (
    <div className="mt-6">
      <Section title="Links">
        <div className="space-y-px">
          {task.links.map((l) => (
            <div key={l} className="group flex h-7 items-center gap-2 rounded-ui-sm px-1.5 text-[12.5px] hover:bg-surface-2">
              <Link2 size={13} className="shrink-0 text-muted" />
              {/^https?:\/\//.test(l) ? (
                <button type="button" onClick={() => openExternal(l)} className="truncate text-left text-accent hover:underline">
                  {l.replace(/^https?:\/\//, "")}
                </button>
              ) : (
                <span className="selectable truncate font-mono text-[12px]">{l}</span>
              )}
              <button type="button" aria-label="Remove link" onClick={() => onChange(task.links.filter((x) => x !== l))} className="ml-auto text-muted opacity-0 group-hover:opacity-100">
                <X size={12} />
              </button>
            </div>
          ))}
          <input
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && text.trim()) {
                onChange([...task.links, text.trim()]);
                setText("");
              }
            }}
            placeholder="Add a URL, file path, branch or PR…"
            className="h-7 w-full bg-transparent px-1.5 text-[12.5px] outline-none placeholder:text-muted/70"
          />
        </div>
      </Section>
    </div>
  );
}

function Reminders({ task }: { task: Detail }) {
  const refresh = () => invalidateAll(queryClient);
  return (
    <div className="mt-6">
      <Section title="Reminders">
        <div className="flex flex-wrap items-center gap-1.5">
          {task.reminders.map((r) => (
            <span key={r.id} className={cn("inline-flex h-6 items-center gap-1 rounded-full bg-surface-2 px-2 text-[12px]", r.fired_at && "text-muted line-through")}>
              <AlarmClock size={12} />
              {formatWhen(r.remind_at, false)}
              <button type="button" aria-label="Remove reminder" onClick={() => call("delete_reminder", { reminder_id: r.id }).then(refresh)} className="ml-0.5 text-muted hover:text-fg">
                <X size={11} />
              </button>
            </span>
          ))}
          <DateField
            value={null}
            presets={false}
            placeholder="Add reminder"
            onChange={(at) => at && call("add_reminder", { ref: task.ref, at }).then(refresh, (e) => toast(errorMessage(e), "error"))}
          />
        </div>
      </Section>
    </div>
  );
}

function Comments({ task }: { task: Detail }) {
  const [text, setText] = useState("");
  const send = async () => {
    if (!text.trim()) return;
    try {
      await call("add_comment", { ref: task.ref, body: text });
      setText("");
      await invalidateAll(queryClient);
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };
  return (
    <div className="mt-6">
      <Section title={`Comments${task.comments.length ? ` · ${task.comments.length}` : ""}`}>
        <div className="space-y-3">
          {task.comments.map((c) => {
            const agent = agentName(c.author);
            return (
              <div key={c.id} className="flex gap-2.5">
                <span className={cn("mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-full", agent ? "bg-agent/15 text-agent" : "bg-surface-2 text-muted")}>
                  {agent ? <Bot size={13} /> : <User size={13} />}
                </span>
                <div className="min-w-0 flex-1">
                  <div className="flex items-baseline gap-2 text-[12px]">
                    <span className={cn("font-semibold", agent && "text-agent")}>{actorLabel(c.author)}</span>
                    <span className="text-muted">{formatTimestamp(c.created_at)}</span>
                  </div>
                  <Markdown>{c.body}</Markdown>
                </div>
              </div>
            );
          })}
          <div className="rounded-ui border border-border bg-bg focus-within:border-accent/50">
            <textarea
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void send();
              }}
              placeholder="Write a comment… (⌘/Ctrl+Enter to send)"
              rows={2}
              className="block w-full resize-none bg-transparent px-3 py-2 text-[13px] outline-none placeholder:text-muted/70"
            />
            {text.trim() && (
              <div className="flex justify-end px-2 pb-2">
                <Button size="sm" variant="primary" onClick={send}>
                  Comment
                </Button>
              </div>
            )}
          </div>
        </div>
      </Section>
    </div>
  );
}

function HistoryList({ task }: { task: Detail }) {
  const [open, setOpen] = useState(false);
  if (!task.history.length) return null;
  return (
    <div className="mt-6">
      <button type="button" onClick={() => setOpen(!open)} className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted hover:text-fg">
        <History size={12} /> History · {task.history.length}
      </button>
      {open && (
        <div className="mt-2 space-y-1.5 border-l border-border pl-3">
          {task.history.map((e) => (
            <div key={e.seq} className="text-[12px]">
              <span className={cn("font-medium", agentName(e.actor) && "text-agent")}>{actorLabel(e.actor)}</span> <span className="text-muted">{e.summary}</span>
              <div className="text-[11px] text-muted/70">{formatTimestamp(e.ts)}</div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function Dependencies({ task }: { task: Detail }) {
  const update = useUpdateTask();
  const select = useUi((s) => s.select);
  const [text, setText] = useState("");
  if (!task.blockers.length && !task.blocking.length && !text && task.category === "done") return null;
  const row = (t: Detail["blockers"][number], removable: boolean) => (
    <div key={t.id} className="group flex h-8 items-center gap-2 rounded-ui-sm px-1.5 hover:bg-surface-2">
      <StatusIcon category={t.category} size={14} />
      <button type="button" onClick={() => select(t.ref)} className={cn("flex-1 truncate text-left text-[13px]", (t.category === "done" || t.category === "cancelled") && "text-muted line-through")}>
        {t.title}
      </button>
      <span className="font-mono text-[10.5px] text-muted/70">{t.ref}</span>
      {removable && (
        <button type="button" aria-label={`Remove dependency on ${t.ref}`} onClick={() => update.mutate({ ref: task.ref, remove_blocked_by: [t.ref] })} className="text-muted opacity-0 group-hover:opacity-100">
          <X size={12} />
        </button>
      )}
    </div>
  );
  return (
    <div className="mt-6">
      <Section title={`Dependencies${task.blocked ? " · blocked" : ""}`}>
        <div className="space-y-px">
          {task.blockers.length > 0 && <div className="flex items-center gap-1.5 px-1.5 pt-1 text-[11.5px] text-muted"><Lock size={11} /> Waiting for</div>}
          {task.blockers.map((b) => row(b, true))}
          <div className="flex h-8 items-center gap-2 px-1.5">
            <Plus size={14} className="text-muted" />
            <input
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && text.trim()) {
                  update.mutate({ ref: task.ref, add_blocked_by: [text.trim().toUpperCase()] });
                  setText("");
                }
              }}
              placeholder="Blocked by… (task reference, e.g. WEB-3)"
              aria-label="Add dependency"
              className="flex-1 bg-transparent text-[13px] outline-none placeholder:text-muted/70"
            />
          </div>
          {task.blocking.length > 0 && <div className="px-1.5 pt-2 text-[11.5px] text-muted">Blocking</div>}
          {task.blocking.map((b) => row(b, false))}
        </div>
      </Section>
    </div>
  );
}

function RunWithAgent({ task }: { task: Detail }) {
  const pop = usePopover();
  const { data: agents = [] } = useAgents();
  const setNav = useUi((s) => s.setNav);
  const [agent, setAgent] = useState("claude");
  const [worktree, setWorktree] = useState(true);
  const [busy, setBusy] = useState(false);
  const names = [...new Set(["claude", "codex", ...agents.map((a) => a.name)])];
  const go = async () => {
    setBusy(true);
    try {
      await call("dispatch_task", { task: task.ref, agent, worktree });
      pop.close();
      toast(`${agent} started on ${task.ref}`, "success");
      setNav({ kind: "runs" });
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(false);
      await invalidateAll(queryClient);
    }
  };
  return (
    <>
      <Button size="sm" variant="outline" icon={<Play size={12} />} onClick={(e) => pop.toggle(e.currentTarget)} title="Run an agent on this task">
        Run
      </Button>
      <Popover anchor={pop.anchor} open={pop.open} onClose={pop.close} align="end" width={270}>
        <div className="space-y-3 p-2.5">
          <div>
            <div className="mb-1 text-[12px] text-muted">Agent</div>
            <select value={agent} onChange={(e) => setAgent(e.target.value)} aria-label="Agent" className="h-8 w-full rounded-ui-sm border border-border bg-surface px-2 text-[13px] outline-none">
              {names.map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
            </select>
          </div>
          <label className="flex items-start gap-2 text-[12.5px]">
            <input type="checkbox" checked={worktree} onChange={(e) => setWorktree(e.target.checked)} className="mt-0.5 accent-[var(--accent)]" />
            <span>
              Isolated git worktree
              <span className="block text-[11.5px] text-muted">Branch tudoli/{task.ref}, your checkout stays untouched</span>
            </span>
          </label>
          <Button variant="primary" className="w-full" disabled={busy} onClick={go} icon={<Play size={13} />}>
            {busy ? "Starting…" : `Run ${agent}`}
          </Button>
          <p className="text-[11.5px] text-muted">The agent gets this task as its prompt, claims it and reports through comments. Configure commands in Settings → Agents.</p>
        </div>
      </Popover>
    </>
  );
}
