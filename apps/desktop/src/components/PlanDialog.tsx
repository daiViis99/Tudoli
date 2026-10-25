import { useEffect, useState } from "react";
import { Bot, ChevronDown, ChevronRight, FolderGit2, Loader2, Sparkles, X } from "lucide-react";
import { call } from "../api/client";
import { invalidateAll, useAgents, useProjects } from "../api/hooks";
import type { PlanStarted, RepoContext } from "../api/types";
import { queryClient } from "../lib/queryClient";
import { errorMessage } from "../lib/format";
import { toast } from "../store/toast";
import { usePlanner } from "../store/planner";
import { useUi } from "../store/ui";
import { Button, IconButton, Input } from "./ui";

/** What Tudoli can read of the project's repository folder — and hands to the planning agent. */
function RepoPreview({ project }: { project: string }) {
  const [open, setOpen] = useState(false);
  const [ctx, setCtx] = useState<RepoContext | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setCtx(null);
    setError(null);
    if (!open) return;
    call<RepoContext>("get_repo_context", { project })
      .then(setCtx)
      .catch((e) => setError(errorMessage(e)));
  }, [open, project]);

  return (
    <div className="rounded-ui border border-border">
      <button type="button" onClick={() => setOpen(!open)} className="flex w-full items-center gap-2 px-3 py-2 text-left text-[12.5px] text-muted hover:text-fg">
        {open ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
        <FolderGit2 size={13} /> Repository context the agent starts from
      </button>
      {open && (
        <div className="space-y-2 border-t border-border px-3 py-2.5 text-[12px]">
          {error && <div className="text-muted">{error}</div>}
          {!ctx && !error && <Loader2 size={13} className="animate-spin text-muted" />}
          {ctx && (
            <>
              <div className="font-mono text-[11.5px] text-muted">
                {ctx.root}
                {ctx.branch ? ` · ${ctx.branch}` : ""} · {ctx.file_count} files
                {ctx.languages.length > 0 && ` · ${ctx.languages.slice(0, 4).map(([e, n]) => `${e} ${n}`).join(", ")}`}
              </div>
              {ctx.docs.length > 0 && <div>Key documents: {ctx.docs.map((d) => d.path).join(", ")}</div>}
              {ctx.recent_commits.length > 0 && (
                <ul className="font-mono text-[11.5px] text-muted">
                  {ctx.recent_commits.slice(0, 5).map((c) => (
                    <li key={c} className="truncate">
                      {c}
                    </li>
                  ))}
                </ul>
              )}
              <div className="text-muted">The agent explores the rest itself; secret files such as .env are never listed.</div>
            </>
          )}
        </div>
      )}
    </div>
  );
}

/** "Plan with an agent": the chosen agent reads the repository and creates the plan in Tudoli. */
export function PlanDialog() {
  const open = useUi((s) => s.planOpen);
  const setOpen = useUi((s) => s.setPlanOpen);
  const nav = useUi((s) => s.nav);
  const select = useUi((s) => s.select);
  const { data: projects = [] } = useProjects();
  const { data: agents = [] } = useAgents();
  const [goal, setGoal] = useState("");
  const [notes, setNotes] = useState("");
  const [project, setProject] = useState<string>("");
  const [agent, setAgent] = useState("claude");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!open) return null;
  const defaultProject = project || (nav.kind === "project" ? nav.key : "INBOX");
  const names = [...new Set(["claude", "codex", ...agents.map((a) => a.name)])];
  const proj = projects.find((p) => p.key === defaultProject);
  const hasRepo = proj?.repo_path;

  const close = () => {
    setOpen(false);
    setGoal("");
    setNotes("");
    setError(null);
  };

  const start = async () => {
    setBusy(true);
    setError(null);
    try {
      const res = await call<PlanStarted>("plan_with_agent", { goal, description: notes || undefined, project: defaultProject, agent });
      usePlanner.getState().track(res.task.ref, res.run.id, agent);
      await invalidateAll(queryClient);
      toast(`${agent} is planning ${res.task.ref}`, "success");
      select(res.task.ref);
      close();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-40 flex items-start justify-center bg-black/30 p-6 pt-[10vh] backdrop-blur-[2px]" onMouseDown={close}>
      <div role="dialog" aria-label="Plan with an agent" onMouseDown={(e) => e.stopPropagation()} className="animate-in flex max-h-[80vh] w-[min(620px,94vw)] flex-col rounded-ui-lg border border-border bg-surface shadow-2xl shadow-black/30">
        <div className="flex items-center gap-2 border-b border-border px-5 py-3">
          <Sparkles size={16} className="text-accent" />
          <h2 className="flex-1 text-[14px] font-semibold">Plan a goal with an agent</h2>
          <IconButton label="Close" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>
        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-5 py-4">
          <Input autoFocus value={goal} onChange={(e) => setGoal(e.target.value)} placeholder="What do you want to get done? e.g. Add dark mode to the web app" onKeyDown={(e) => e.key === "Enter" && goal.trim() && !busy && void start()} aria-label="Goal" />
          <textarea value={notes} onChange={(e) => setNotes(e.target.value)} placeholder="Constraints or context (optional)" aria-label="Notes" rows={2} className="w-full resize-none rounded-ui-sm border border-border bg-bg px-2.5 py-1.5 text-[13px] outline-none focus:border-accent" />
          <div className="flex items-center gap-2 text-[13px]">
            <label className="flex items-center gap-1.5 text-muted">
              <Bot size={13} /> Agent
              <select value={agent} onChange={(e) => setAgent(e.target.value)} aria-label="Agent" className="h-8 rounded-ui-sm border border-border bg-surface px-2 text-fg">
                {names.map((n) => (
                  <option key={n}>{n}</option>
                ))}
              </select>
            </label>
            <label className="flex items-center gap-1.5 text-muted">
              Project
              <select value={defaultProject} onChange={(e) => setProject(e.target.value)} aria-label="Project" className="h-8 rounded-ui-sm border border-border bg-surface px-2 text-fg">
                {projects.map((p) => (
                  <option key={p.id} value={p.key}>
                    {p.name}
                  </option>
                ))}
              </select>
            </label>
          </div>
          {hasRepo ? (
            <RepoPreview project={defaultProject} />
          ) : (
            <p className="text-[12.5px] text-muted">{proj && proj.kind !== "code" ? "This is a personal project, so the agent plans from your goal alone — no files involved." : "This project has no repository folder linked, so the agent will plan from the goal alone. Link a folder in Settings → Projects to let it read your code."}</p>
          )}
          <p className="text-[12px] text-muted">
            The agent explores the repository, creates the steps with their dependencies in Tudoli and leaves a note. You get a summary when it is done — it never changes your files while planning.
          </p>
          {error && <div className="rounded-ui-sm bg-danger/10 px-3 py-2 text-[12.5px] text-danger">{error}</div>}
        </div>
        <div className="flex items-center gap-3 border-t border-border px-5 py-3">
          <Button className="ml-auto" variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button variant="primary" disabled={busy || !goal.trim()} onClick={start} icon={busy ? <Loader2 size={13} className="animate-spin" /> : <Sparkles size={13} />}>
            Plan with {agent}
          </Button>
        </div>
      </div>
    </div>
  );
}
