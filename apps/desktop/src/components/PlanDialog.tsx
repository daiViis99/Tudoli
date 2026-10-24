import { useState } from "react";
import { ArrowRight, Loader2, Plus, Sparkles, Trash2, X } from "lucide-react";
import { call } from "../api/client";
import { invalidateAll, useProjects } from "../api/hooks";
import type { PlanInput, PlanResult, PlanStep } from "../api/types";
import { queryClient } from "../lib/queryClient";
import { errorMessage } from "../lib/format";
import { toast } from "../store/toast";
import { useUi } from "../store/ui";
import { useVoice } from "../store/voice";
import { Button, IconButton, Input } from "./ui";

/** "Plan with AI": describe a goal, review the drafted steps and their dependencies, create them. */
export function PlanDialog() {
  const open = useUi((s) => s.planOpen);
  const setOpen = useUi((s) => s.setPlanOpen);
  const nav = useUi((s) => s.nav);
  const select = useUi((s) => s.select);
  const setNav = useUi((s) => s.setNav);
  const hasKey = useVoice((s) => s.hasKey);
  const openSettings = useUi((s) => s.openSettings);
  const { data: projects = [] } = useProjects();
  const [goal, setGoal] = useState("");
  const [project, setProject] = useState<string>("");
  const [queue, setQueue] = useState(true);
  const [steps, setSteps] = useState<PlanStep[] | null>(null);
  const [description, setDescription] = useState("");
  const [busy, setBusy] = useState<"draft" | "create" | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (!open) return null;
  const defaultProject = project || (nav.kind === "project" ? nav.key : "INBOX");

  const close = () => {
    setOpen(false);
    setSteps(null);
    setGoal("");
    setError(null);
  };

  const draft = async () => {
    setBusy("draft");
    setError(null);
    try {
      const plan = await call<PlanInput>("voice_plan", { goal, project: defaultProject });
      setSteps(plan.steps ?? []);
      setDescription(plan.description ?? "");
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(null);
    }
  };

  const create = async () => {
    if (!steps?.length) return;
    setBusy("create");
    try {
      const res = await call<PlanResult>("create_plan", {
        goal,
        description,
        project: defaultProject,
        assignee: queue ? "agent:*" : undefined,
        steps,
      });
      await invalidateAll(queryClient);
      toast(`Planned ${res.goal.ref} in ${res.steps.length} steps`, "success");
      setNav(res.goal.project_key === "INBOX" ? { kind: "inbox" } : { kind: "project", key: res.goal.project_key });
      select(res.goal.ref);
      close();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(null);
    }
  };

  const update = (i: number, patch: Partial<PlanStep>) => setSteps((s) => s!.map((x, j) => (j === i ? { ...x, ...patch } : x)));
  const remove = (i: number) =>
    setSteps((s) =>
      s!
        .filter((_, j) => j !== i)
        .map((x) => ({ ...x, depends_on: (x.depends_on ?? []).filter((d) => d !== i).map((d) => (d > i ? d - 1 : d)) })),
    );

  return (
    <div className="fixed inset-0 z-40 flex items-start justify-center bg-black/30 p-6 pt-[10vh] backdrop-blur-[2px]" onMouseDown={close}>
      <div role="dialog" aria-label="Plan with AI" onMouseDown={(e) => e.stopPropagation()} className="animate-in flex max-h-[80vh] w-[min(680px,94vw)] flex-col rounded-ui-lg border border-border bg-surface shadow-2xl shadow-black/30">
        <div className="flex items-center gap-2 border-b border-border px-5 py-3">
          <Sparkles size={16} className="text-accent" />
          <h2 className="flex-1 text-[14px] font-semibold">Plan a goal with AI</h2>
          <IconButton label="Close" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-5 py-4">
          <div className="flex gap-2">
            <Input autoFocus value={goal} onChange={(e) => setGoal(e.target.value)} placeholder="What do you want to get done? e.g. Add dark mode to the web app" onKeyDown={(e) => e.key === "Enter" && goal.trim() && hasKey && void draft()} aria-label="Goal" />
            <select value={defaultProject} onChange={(e) => setProject(e.target.value)} aria-label="Project" className="h-8 rounded-ui-sm border border-border bg-surface px-2 text-[13px]">
              {projects.map((p) => (
                <option key={p.id} value={p.key}>
                  {p.name}
                </option>
              ))}
            </select>
            <Button variant="primary" disabled={!goal.trim() || !hasKey || busy !== null} onClick={draft} icon={busy === "draft" ? <Loader2 size={13} className="animate-spin" /> : <Sparkles size={13} />}>
              Draft
            </Button>
          </div>
          {!hasKey && (
            <p className="text-[12.5px] text-muted">
              Needs your OpenAI key.{" "}
              <button type="button" className="text-accent underline" onClick={() => (close(), openSettings("voice"))}>
                Add it in Settings → Voice
              </button>
              . Agents can also create plans themselves with <code className="font-mono">tudoli plan</code>.
            </p>
          )}
          {error && <div className="rounded-ui-sm bg-danger/10 px-3 py-2 text-[12.5px] text-danger">{error}</div>}
          {steps && (
            <div className="space-y-2">
              <div className="text-[11px] font-semibold uppercase tracking-wider text-muted">Steps — edit before creating</div>
              {steps.map((s, i) => (
                <div key={i} className="rounded-ui border border-border p-2.5">
                  <div className="flex items-center gap-2">
                    <span className="w-5 text-right font-mono text-[12px] text-muted">{i + 1}</span>
                    <Input value={s.title} onChange={(e) => update(i, { title: e.target.value })} aria-label={`Step ${i + 1} title`} />
                    <IconButton label={`Remove step ${i + 1}`} onClick={() => remove(i)}>
                      <Trash2 size={13} />
                    </IconButton>
                  </div>
                  <div className="mt-1.5 flex items-center gap-2 pl-7 text-[12px] text-muted">
                    <ArrowRight size={12} />
                    <span>after steps</span>
                    <input
                      value={(s.depends_on ?? []).map((d) => d + 1).join(", ")}
                      onChange={(e) =>
                        update(i, {
                          depends_on: e.target.value
                            .split(/[\s,]+/)
                            .map((n) => Number(n) - 1)
                            .filter((n) => Number.isInteger(n) && n >= 0 && n < steps.length && n !== i),
                        })
                      }
                      placeholder="none"
                      aria-label={`Step ${i + 1} depends on`}
                      className="h-6 w-24 rounded border border-border bg-bg px-1.5 text-fg outline-none"
                    />
                    {s.estimate_min ? <span>~{s.estimate_min} min</span> : null}
                  </div>
                  {s.description && <div className="mt-1 pl-7 text-[12px] text-muted">{s.description}</div>}
                </div>
              ))}
              <Button size="sm" variant="ghost" icon={<Plus size={12} />} onClick={() => setSteps((s) => [...s!, { title: "", depends_on: [] }])}>
                Add step
              </Button>
            </div>
          )}
        </div>
        {steps && (
          <div className="flex items-center gap-3 border-t border-border px-5 py-3">
            <label className="flex items-center gap-2 text-[12.5px]">
              <input type="checkbox" checked={queue} onChange={(e) => setQueue(e.target.checked)} className="accent-[var(--accent)]" />
              Queue the steps for agents
            </label>
            <Button className="ml-auto" variant="outline" onClick={close}>
              Cancel
            </Button>
            <Button variant="primary" disabled={busy !== null || steps.length === 0 || steps.some((s) => !s.title.trim())} onClick={create} icon={busy === "create" ? <Loader2 size={13} className="animate-spin" /> : undefined}>
              Create plan
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}
