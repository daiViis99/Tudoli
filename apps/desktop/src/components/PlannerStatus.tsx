import { Bot, Check, ExternalLink, Loader2, TriangleAlert, X } from "lucide-react";
import { usePlanner, type PlanTrack } from "../store/planner";
import { useUi } from "../store/ui";
import { IconButton } from "./ui";

function Card({ plan }: { plan: PlanTrack }) {
  const dismiss = usePlanner((s) => s.dismiss);
  const select = useUi((s) => s.select);
  const setNav = useUi((s) => s.setNav);
  const busy = plan.phase === "planning" || plan.phase === "summarizing";
  return (
    <div role="status" className="animate-in w-[min(380px,92vw)] rounded-ui-lg border border-border bg-surface p-3 shadow-xl shadow-black/20">
      <div className="flex items-center gap-2 text-[13px] font-medium">
        {busy ? <Loader2 size={14} className="animate-spin text-agent" /> : plan.phase === "failed" ? <TriangleAlert size={14} className="text-danger" /> : <Check size={14} className="text-success" />}
        <span className="flex-1 truncate">
          {plan.phase === "planning" && `${plan.agent} is reading the repository and planning ${plan.task}…`}
          {plan.phase === "summarizing" && "Summarizing the plan…"}
          {plan.phase === "done" && `${plan.task} is planned${plan.steps ? ` in ${plan.steps} steps` : ""}`}
          {plan.phase === "failed" && `Planning ${plan.task} failed`}
        </span>
        <IconButton label="Dismiss" onClick={() => dismiss(plan.task)}>
          <X size={13} />
        </IconButton>
      </div>
      {plan.summary && <p className="mt-2 whitespace-pre-wrap text-[12.5px] leading-relaxed text-fg/90">{plan.summary}</p>}
      {plan.error && <p className="mt-2 text-[12.5px] text-danger">{plan.error}</p>}
      <div className="mt-2.5 flex items-center gap-3 text-[12px]">
        <button type="button" className="flex items-center gap-1 text-accent hover:underline" onClick={() => select(plan.task)}>
          <ExternalLink size={11} /> Open {plan.task}
        </button>
        {(plan.phase === "planning" || plan.phase === "failed") && (
          <button type="button" className="flex items-center gap-1 text-muted hover:text-fg" onClick={() => setNav({ kind: "runs" })}>
            <Bot size={11} /> Run log
          </button>
        )}
      </div>
    </div>
  );
}

/** Floating status of goals that agents are planning, with the assistant's summary when done. */
export function PlannerStatus() {
  const plans = usePlanner((s) => s.plans);
  if (plans.length === 0) return null;
  return (
    <div className="fixed bottom-4 left-4 z-30 flex flex-col gap-2">
      {plans.map((p) => (
        <Card key={p.task} plan={p} />
      ))}
    </div>
  );
}
