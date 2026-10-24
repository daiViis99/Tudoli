import { create } from "zustand";
import { call } from "../api/client";
import type { Run, TaskDetail } from "../api/types";
import { queryClient } from "../lib/queryClient";
import { errorMessage } from "../lib/format";
import { speak } from "../voice/engine";
import { toast } from "./toast";
import { useVoice } from "./voice";

export type PlanPhase = "planning" | "summarizing" | "done" | "failed";

/** A goal an agent is planning in the background (the agent plans; the assistant summarizes). */
export interface PlanTrack {
  task: string;
  run: number;
  agent: string;
  phase: PlanPhase;
  steps: number;
  summary: string;
  error: string | null;
}

interface PlannerState {
  plans: PlanTrack[];
  track: (task: string, run: number, agent?: string) => void;
  dismiss: (task: string) => void;
}

const patchPlan = (task: string, patch: Partial<PlanTrack>) =>
  usePlanner.setState((s) => ({ plans: s.plans.map((p) => (p.task === task ? { ...p, ...patch } : p)) }));

/** Plain fallback when no AI summary is available: the agent's own note and the step titles. */
function localSummary(d: TaskDetail): string {
  const note = [...d.comments].reverse().find((c) => c.author.startsWith("agent:"))?.body;
  const steps = d.subtasks.map((s, i) => `${i + 1}. ${s.title}`).join("\n");
  return [note, steps].filter(Boolean).join("\n\n");
}

async function summarize(plan: PlanTrack) {
  const voice = useVoice.getState();
  try {
    if (voice.config.enabled && voice.hasKey) {
      const r = await call<{ summary: string; steps: number }>("voice_summarize_plan", { task: plan.task, run: plan.run });
      patchPlan(plan.task, { phase: "done", summary: r.summary, steps: r.steps });
      if (voice.config.speak_replies) speak(r.summary, voice.config.language);
      return;
    }
  } catch (e) {
    toast(`Could not summarize the plan: ${errorMessage(e)}`, "error");
  }
  const d = await call<TaskDetail>("get_task", { ref: plan.task });
  patchPlan(plan.task, { phase: "done", summary: localSummary(d), steps: d.subtasks.length });
}

async function poll(plan: PlanTrack) {
  try {
    const run = await call<Run>("get_run", { id: plan.run });
    if (run.status === "running") return;
    void queryClient.invalidateQueries({ queryKey: ["tudoli"] });
    if (run.status !== "succeeded") {
      patchPlan(plan.task, { phase: "failed", error: run.error ?? `The planning run ${run.status}.` });
      toast(`Planning ${plan.task} ${run.status}`, "error");
      return;
    }
    patchPlan(plan.task, { phase: "summarizing" });
    await summarize(plan);
    toast(`${plan.agent} planned ${plan.task}`, "success");
  } catch (e) {
    patchPlan(plan.task, { phase: "failed", error: errorMessage(e) });
  }
}

export const usePlanner = create<PlannerState>((set) => ({
  plans: [],
  track: (task, run, agent = "agent") =>
    set((s) => ({
      plans: [{ task, run, agent, phase: "planning", steps: 0, summary: "", error: null }, ...s.plans.filter((p) => p.task !== task)],
    })),
  dismiss: (task) => set((s) => ({ plans: s.plans.filter((p) => p.task !== task) })),
}));

let timer: ReturnType<typeof setInterval> | null = null;
const inFlight = new Set<string>();

/** Poll running plans until they finish. Safe to call once at startup. */
export function startPlannerWatch(): () => void {
  if (timer) return () => {};
  timer = setInterval(() => {
    for (const p of usePlanner.getState().plans) {
      if (p.phase !== "planning" || inFlight.has(p.task)) continue;
      inFlight.add(p.task);
      void poll(p).finally(() => inFlight.delete(p.task));
    }
  }, 1500);
  return () => {
    if (timer) clearInterval(timer);
    timer = null;
  };
}
