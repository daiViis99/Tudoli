import { useEffect, useState } from "react";
import { ArrowDown, ArrowUp, Archive, ArchiveRestore, Bot, FolderGit2, Plus, RotateCcw, Trash2 } from "lucide-react";
import { call } from "../api/client";
import { invalidateAll, useAgents, useDefaultPolicy, useFields, useProjects, useSettings, useStatuses } from "../api/hooks";
import { CAPABILITIES, type AgentPolicy, type Autonomy, type Capability, type FieldKind, type StatusCategory } from "../api/types";
import { queryClient } from "../lib/queryClient";
import { toast } from "../store/toast";
import { Button, Input, Section, Select, Switch } from "../components/ui";
import { InlineText } from "../components/Fields";
import { StatusIcon } from "../components/TaskBits";
import { cn, errorMessage, formatTimestamp } from "../lib/format";

async function run(method: string, params: object, success?: string) {
  try {
    const r = await call(method, params);
    if (success) toast(success, "success");
    return r;
  } catch (e) {
    toast(errorMessage(e), "error");
  } finally {
    await invalidateAll(queryClient);
  }
}

const CATEGORIES: { value: StatusCategory; label: string }[] = [
  { value: "todo", label: "To do" },
  { value: "in_progress", label: "In progress" },
  { value: "done", label: "Done" },
  { value: "cancelled", label: "Cancelled" },
];

export function WorkflowTab() {
  const { data: statuses = [] } = useStatuses();
  const { data: fields = [] } = useFields();
  const [name, setName] = useState("");
  const [cat, setCat] = useState<StatusCategory>("in_progress");
  const [field, setField] = useState({ name: "", kind: "text" as FieldKind, options: "" });
  const global = statuses.filter((s) => s.project_id === null);

  const move = (i: number, dir: -1 | 1) => {
    const a = global[i];
    const b = global[i + dir];
    if (!a || !b) return;
    void run("update_status", { id: a.id, position: b.position }).then(() => run("update_status", { id: b.id, position: a.position }));
  };

  return (
    <div className="space-y-8">
      <Section title="Statuses">
        <p className="text-[12.5px] text-muted">Your workflow columns. Each status belongs to a category that decides whether a task counts as open, in progress or closed — agents use the categories too.</p>
        <div className="divide-y divide-border/60 rounded-ui border border-border">
          {global.map((s, i) => (
            <div key={s.id} className="flex items-center gap-2 px-3 py-1.5">
              <label className="relative h-5 w-5 cursor-pointer" title="Color">
                <StatusIcon category={s.category} color={s.color} />
                <input type="color" value={s.color ?? "#888888"} onChange={(e) => run("update_status", { id: s.id, color: e.target.value })} className="absolute inset-0 cursor-pointer opacity-0" />
              </label>
              <InlineText value={s.name} onCommit={(v) => v.trim() && run("update_status", { id: s.id, name: v.trim() })} className="flex-1" />
              <Select<StatusCategory> value={s.category} onChange={(category) => run("update_status", { id: s.id, category })} options={CATEGORIES} className="h-7 text-[12px]" />
              <button type="button" aria-label="Move up" disabled={i === 0} onClick={() => move(i, -1)} className="p-1 text-muted hover:text-fg disabled:opacity-30">
                <ArrowUp size={13} />
              </button>
              <button type="button" aria-label="Move down" disabled={i === global.length - 1} onClick={() => move(i, 1)} className="p-1 text-muted hover:text-fg disabled:opacity-30">
                <ArrowDown size={13} />
              </button>
              <button type="button" aria-label={`Delete ${s.name}`} onClick={() => window.confirm(`Delete status “${s.name}”? Its tasks move to another status of the same category.`) && run("delete_status", { id: s.id })} className="p-1 text-muted hover:text-danger">
                <Trash2 size={13} />
              </button>
            </div>
          ))}
        </div>
        <div className="flex gap-2">
          <Input value={name} onChange={(e) => setName(e.target.value)} placeholder="New status, e.g. Blocked" />
          <Select<StatusCategory> value={cat} onChange={setCat} options={CATEGORIES} />
          <Button
            icon={<Plus size={13} />}
            disabled={!name.trim()}
            onClick={() => {
              void run("create_status", { name: name.trim(), category: cat });
              setName("");
            }}
          >
            Add
          </Button>
        </div>
      </Section>

      <Section title="Custom fields">
        <p className="text-[12.5px] text-muted">Extra properties on every task — story points, environment, PR URL… Agents can set them by name.</p>
        {fields.length > 0 && (
          <div className="divide-y divide-border/60 rounded-ui border border-border">
            {fields.map((f) => (
              <div key={f.id} className="flex items-center gap-3 px-3 py-2 text-[13px]">
                <span className="flex-1">{f.name}</span>
                <span className="rounded bg-surface-2 px-1.5 text-[11.5px] text-muted">{f.kind}</span>
                {f.options.length > 0 && <span className="truncate text-[12px] text-muted">{f.options.join(" · ")}</span>}
                <button type="button" aria-label={`Delete ${f.name}`} onClick={() => window.confirm(`Delete field “${f.name}” and its values?`) && run("delete_field", { id: f.id })} className="p-1 text-muted hover:text-danger">
                  <Trash2 size={13} />
                </button>
              </div>
            ))}
          </div>
        )}
        <div className="flex flex-wrap gap-2">
          <Input value={field.name} onChange={(e) => setField({ ...field, name: e.target.value })} placeholder="Field name" className="w-44" />
          <Select<FieldKind>
            value={field.kind}
            onChange={(kind) => setField({ ...field, kind })}
            options={(["text", "number", "select", "date", "bool", "url"] as FieldKind[]).map((k) => ({ value: k, label: k }))}
          />
          {field.kind === "select" && <Input value={field.options} onChange={(e) => setField({ ...field, options: e.target.value })} placeholder="Options, comma separated" className="w-56" />}
          <Button
            icon={<Plus size={13} />}
            disabled={!field.name.trim()}
            onClick={() => {
              void run("create_field", {
                name: field.name.trim(),
                kind: field.kind,
                options: field.options.split(",").map((o) => o.trim()).filter(Boolean),
              });
              setField({ name: "", kind: "text", options: "" });
            }}
          >
            Add field
          </Button>
        </div>
      </Section>
    </div>
  );
}

export function ProjectsTab() {
  const { data: projects = [] } = useProjects(true);
  const [form, setForm] = useState({ name: "", key: "", repo: "" });
  return (
    <div className="space-y-8">
      <Section title="Projects">
        <p className="text-[12.5px] text-muted">
          Link a project to a git repository and the CLI/MCP server will use it automatically when run inside that folder. You can also run <code className="font-mono">tudoli init</code> in the repo.
        </p>
        <div className="divide-y divide-border/60 rounded-ui border border-border">
          {projects.map((p) => (
            <div key={p.id} className={cn("flex items-center gap-2 px-3 py-2", p.archived && "opacity-60")}>
              <label className="relative h-4 w-4 shrink-0 cursor-pointer rounded" style={{ background: p.color ?? "var(--muted)" }} title="Color">
                <input type="color" value={p.color ?? "#64748b"} onChange={(e) => run("update_project", { project: p.key, color: e.target.value })} className="absolute inset-0 cursor-pointer opacity-0" />
              </label>
              <InlineText value={p.name} onCommit={(v) => v.trim() && run("update_project", { project: p.key, name: v.trim() })} className="w-40 font-medium" />
              <span className="w-16 shrink-0 font-mono text-[11.5px] text-muted">{p.key}</span>
              <div className="flex min-w-0 flex-1 items-center gap-1">
                <FolderGit2 size={13} className="shrink-0 text-muted" />
                <InlineText value={p.repo_path ?? ""} placeholder="Repository path" onCommit={(v) => run("update_project", { project: p.key, repo_path: v.trim() || null })} className="font-mono text-[12px]" />
              </div>
              {p.key !== "INBOX" && (
                <>
                  <button type="button" aria-label={p.archived ? "Unarchive" : "Archive"} title={p.archived ? "Unarchive" : "Archive"} onClick={() => run("update_project", { project: p.key, archived: !p.archived })} className="p-1 text-muted hover:text-fg">
                    {p.archived ? <ArchiveRestore size={13} /> : <Archive size={13} />}
                  </button>
                  <button
                    type="button"
                    aria-label={`Delete ${p.name}`}
                    onClick={() => window.prompt(`This deletes ${p.name} and all ${p.open_tasks}+ tasks. Type the key ${p.key} to confirm.`) === p.key && run("delete_project", { project: p.key }, `Deleted ${p.name}`)}
                    className="p-1 text-muted hover:text-danger"
                  >
                    <Trash2 size={13} />
                  </button>
                </>
              )}
            </div>
          ))}
        </div>
        <div className="flex flex-wrap gap-2">
          <Input value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} placeholder="Name" className="w-44" />
          <Input value={form.key} onChange={(e) => setForm({ ...form, key: e.target.value.toUpperCase() })} placeholder="KEY (optional)" className="w-28 font-mono" />
          <Input value={form.repo} onChange={(e) => setForm({ ...form, repo: e.target.value })} placeholder="/path/to/repo (optional)" className="min-w-[200px] flex-1 font-mono" />
          <Button
            icon={<Plus size={13} />}
            disabled={!form.name.trim()}
            onClick={() => {
              void run("create_project", { name: form.name.trim(), key: form.key || undefined, repo_path: form.repo.trim() || undefined }, "Project created");
              setForm({ name: "", key: "", repo: "" });
            }}
          >
            Create
          </Button>
        </div>
      </Section>
    </div>
  );
}

const CAP_HINT: Record<Capability, string> = {
  read: "See tasks and projects",
  create: "Add tasks and projects",
  update: "Edit and complete tasks",
  delete: "Permanently delete",
  schedule: "Due dates, time blocks, reminders",
  claim: "Take tasks from the queue",
  comment: "Post progress comments",
};

const AUTONOMY: { value: Autonomy; label: string; hint: string }[] = [
  { value: "suggest", label: "Suggest", hint: "Every change waits in the Review inbox for your approval" },
  { value: "review", label: "Review", hint: "Changes apply; finishing a task asks for your review" },
  { value: "autonomous", label: "Autonomous", hint: "Everything applies immediately" },
];

function PolicyEditor({ policy, onChange }: { policy: AgentPolicy; onChange: (p: AgentPolicy) => void }) {
  return (
    <div className="space-y-3">
      <div>
        <div className="mb-1 text-[12px] text-muted">Autonomy</div>
        <div className="inline-flex rounded-ui-sm bg-surface-2 p-0.5 text-[12.5px]" role="radiogroup" aria-label="Autonomy">
          {AUTONOMY.map((a) => (
            <button
              key={a.value}
              type="button"
              role="radio"
              aria-checked={policy.autonomy === a.value}
              title={a.hint}
              onClick={() => onChange({ ...policy, autonomy: a.value })}
              className={cn("rounded-[calc(var(--radius)*0.5)] px-3 py-1", policy.autonomy === a.value ? "bg-surface text-fg shadow-sm" : "text-muted hover:text-fg")}
            >
              {a.label}
            </button>
          ))}
        </div>
        <div className="mt-1 text-[11.5px] text-muted">{AUTONOMY.find((a) => a.value === policy.autonomy)?.hint}</div>
      </div>
      <div className="grid grid-cols-2 gap-x-6 gap-y-2 sm:grid-cols-4">
        {CAPABILITIES.map((c) => (
          <label key={c} className="flex items-center gap-2" title={CAP_HINT[c]}>
            <Switch checked={policy[c]} onChange={(v) => onChange({ ...policy, [c]: v })} label={c} />
            <span className={cn("text-[12.5px] capitalize", c === "delete" && policy[c] && "text-danger")}>{c}</span>
          </label>
        ))}
      </div>
    </div>
  );
}

function DispatchSettings() {
  const { data: agents = [] } = useAgents();
  const { data: settings } = useSettings();
  const [defaults, setDefaults] = useState<Record<string, string>>({});
  const [result, setResult] = useState<Record<string, { ok: boolean; text: string }>>({});
  useEffect(() => {
    call<Record<string, string>>("dispatch_defaults").then(setDefaults).catch(() => {});
  }, []);
  const configured = (settings?.["dispatch.agents"] ?? {}) as Record<string, { command?: string }>;
  const names = [...new Set(["claude", "codex", ...agents.map((a) => a.name)])];
  const save = async (name: string, command: string) => {
    const next = { ...configured, [name]: { command } };
    if (!command.trim()) delete next[name];
    await run("set_setting", { key: "dispatch.agents", value: Object.keys(next).length ? next : null });
  };
  const test = async (name: string, command: string) => {
    try {
      const r = await call<{ detail: string }>("test_agent_command", { agent: name, command: command || undefined });
      setResult((x) => ({ ...x, [name]: { ok: true, text: r.detail } }));
    } catch (e) {
      setResult((x) => ({ ...x, [name]: { ok: false, text: errorMessage(e) } }));
    }
  };
  return (
    <Section title="Dispatch commands">
      <p className="text-[12.5px] text-muted">
        What “Run with agent” starts for each agent. Placeholders: <code className="font-mono">{"{prompt}"}</code> (prompt as one argument),{" "}
        <code className="font-mono">{"{prompt_file}"}</code>, <code className="font-mono">{"{ref}"}</code>, <code className="font-mono">{"{cwd}"}</code>. Without a prompt
        placeholder the task prompt is sent on standard input. Leave empty to use the default. Agents run unattended, so allow what they need (for Claude Code e.g.{" "}
        <code className="font-mono">--permission-mode acceptEdits</code> or <code className="font-mono">--allowedTools</code>).
      </p>
      <div className="space-y-2">
        {names.map((name) => (
          <div key={name}>
            <div className="flex items-center gap-2">
              <span className="w-24 shrink-0 truncate text-[13px] font-medium text-agent">{name}</span>
              <InlineText
                value={configured[name]?.command ?? ""}
                placeholder={defaults[name] ?? "command template, e.g. myagent --file {prompt_file}"}
                onCommit={(v) => save(name, v.trim())}
                className="font-mono text-[12px]"
              />
              <Button size="sm" variant="outline" onClick={() => test(name, configured[name]?.command ?? "")}>
                Test
              </Button>
            </div>
            {result[name] && <div className={cn("mt-1 pl-[104px] text-[11.5px]", result[name].ok ? "text-success" : "text-danger")}>{result[name].text}</div>}
          </div>
        ))}
      </div>
    </Section>
  );
}

export function AgentsTab() {
  const { data: agents = [] } = useAgents();
  const { data: def } = useDefaultPolicy();
  return (
    <div className="space-y-8">
      <Section title="Default permissions">
        <p className="text-[12.5px] text-muted">Applied to every agent that doesn’t have its own rules — including new agents the first time they connect.</p>
        {def && <PolicyEditor policy={def} onChange={(policy) => run("set_default_agent_policy", { policy })} />}
      </Section>
      <Section title="Agents">
        {agents.length === 0 && <p className="text-[12.5px] text-muted">No agent has connected yet. Agents appear here after their first CLI or MCP call.</p>}
        <div className="space-y-3">
          {agents.map((a) => (
            <div key={a.name} className="rounded-ui border border-border p-3">
              <div className="mb-3 flex items-center gap-2">
                <span className="flex h-7 w-7 items-center justify-center rounded-full bg-agent/15 text-agent">
                  <Bot size={14} />
                </span>
                <div className="min-w-0 flex-1">
                  <div className="text-[13px] font-semibold">{a.name}</div>
                  <div className="text-[11.5px] text-muted">
                    Last seen {formatTimestamp(a.last_seen)} · {a.custom ? "custom rules" : "default rules"}
                    {a.active_claims > 0 && ` · working on ${a.active_claims}`}
                  </div>
                </div>
                {a.custom && (
                  <Button size="sm" variant="ghost" icon={<RotateCcw size={12} />} onClick={() => run("set_agent_policy", { name: a.name, policy: null })}>
                    Use default
                  </Button>
                )}
                <Button size="sm" variant="ghost" icon={<Trash2 size={12} />} onClick={() => window.confirm(`Forget agent ${a.name}?`) && run("remove_agent", { name: a.name })}>
                  Forget
                </Button>
              </div>
              <PolicyEditor policy={a.policy} onChange={(policy) => run("set_agent_policy", { name: a.name, policy })} />
              <div className="mt-3 flex items-center gap-2">
                <span className="text-[12.5px] text-muted">Projects</span>
                <InlineText
                  value={a.policy.projects?.join(", ") ?? ""}
                  placeholder="All projects (or list keys: WEB, API)"
                  onCommit={(v) => {
                    const keys = v.split(/[\s,]+/).map((k) => k.trim().toUpperCase()).filter(Boolean);
                    void run("set_agent_policy", { name: a.name, policy: { ...a.policy, projects: keys.length ? keys : null } });
                  }}
                  className="font-mono text-[12px]"
                />
              </div>
            </div>
          ))}
        </div>
      </Section>
      <DispatchSettings />
    </div>
  );
}
