import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";
import { useToasts } from "../store/toast";
import { cn } from "../lib/format";

export function Toaster() {
  const toasts = useToasts((s) => s.toasts);
  const dismiss = useToasts((s) => s.dismiss);
  return (
    <div className="pointer-events-none fixed right-4 bottom-4 z-[60] flex flex-col items-end gap-2" role="status" aria-live="polite">
      {toasts.map((t) => (
        <div key={t.id} className="animate-in pointer-events-auto flex max-w-sm items-start gap-2.5 rounded-ui border border-border bg-surface px-3 py-2.5 text-[13px] shadow-lg shadow-black/10">
          <span className={cn("mt-px", t.kind === "error" ? "text-danger" : t.kind === "success" ? "text-success" : "text-info")}>
            {t.kind === "error" ? <AlertCircle size={15} /> : t.kind === "success" ? <CheckCircle2 size={15} /> : <Info size={15} />}
          </span>
          <span className="flex-1">{t.message}</span>
          {t.action && (
            <button type="button" onClick={t.action.run} className="font-medium text-accent">
              {t.action.label}
            </button>
          )}
          <button type="button" aria-label="Dismiss" onClick={() => dismiss(t.id)} className="text-muted hover:text-fg">
            <X size={13} />
          </button>
        </div>
      ))}
    </div>
  );
}
