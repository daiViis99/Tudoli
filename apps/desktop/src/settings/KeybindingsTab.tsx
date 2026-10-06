import { useEffect, useMemo, useState } from "react";
import { AlertTriangle, RotateCcw, X } from "lucide-react";
import { ACTIONS, effectiveBindings } from "../keys/actions";
import { chordFromEvent, findConflicts, normalizeCombo } from "../keys/keymap";
import { usePrefs } from "../store/prefs";
import { Button, Kbd } from "../components/ui";
import { cn } from "../lib/format";

/** Captures one chord, or a two-step sequence when the second key follows quickly. */
function Recorder({ onDone, onCancel }: { onDone: (combo: string) => void; onCancel: () => void }) {
  const [first, setFirst] = useState<string | null>(null);
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape" && !first) return onCancel();
      const chord = chordFromEvent(e);
      if (!chord) return;
      if (first) onDone(`${first} ${chord}`);
      else setFirst(chord);
    };
    window.addEventListener("keydown", handler, true);
    // Commit a single chord unless a second key follows quickly.
    const timer = first ? window.setTimeout(() => onDone(first), 700) : undefined;
    return () => {
      window.removeEventListener("keydown", handler, true);
      window.clearTimeout(timer);
    };
  }, [first, onDone, onCancel]);
  return (
    <span data-recording-shortcut className="inline-flex h-6 items-center gap-1.5 rounded border border-accent bg-accent/10 px-2 text-[11.5px] text-accent">
      {first ? <Kbd combo={first} /> : "Press keys…"}
    </span>
  );
}

export function KeybindingsTab() {
  const overrides = usePrefs((s) => s.keybindings);
  const setKeybinding = usePrefs((s) => s.setKeybinding);
  const reset = usePrefs((s) => s.resetKeybindings);
  const [recording, setRecording] = useState<string | null>(null);
  const bindings = effectiveBindings(overrides);
  const conflicts = useMemo(() => findConflicts(bindings), [bindings]);
  const conflicted = (combo: string) => conflicts.has(normalizeCombo(combo));

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <p className="text-[12.5px] text-muted">
          Click a shortcut to change it. Two-key sequences like <Kbd combo="g i" /> are supported. Shortcuts are stored in your Tudoli database.
        </p>
        <Button size="sm" variant="outline" icon={<RotateCcw size={13} />} onClick={reset}>
          Reset all
        </Button>
      </div>
      {(["General", "Navigation", "Task", "View"] as const).map((section) => (
        <div key={section}>
          <h3 className="mb-1 text-[11px] font-semibold uppercase tracking-wider text-muted">{section}</h3>
          <div className="divide-y divide-border/60 rounded-ui border border-border">
            {ACTIONS.filter((a) => a.section === section).map((a) => {
              const combos = bindings[a.id] ?? [];
              const custom = !!overrides[a.id];
              return (
                <div key={a.id} className="flex items-center gap-3 px-3 py-2">
                  <span className="flex-1 text-[13px]">{a.title}</span>
                  <div className="flex flex-wrap items-center justify-end gap-1.5">
                    {combos.map((c) => (
                      <span key={c} className={cn("group inline-flex items-center gap-1 rounded px-1", conflicted(c) && "bg-warning/15")} title={conflicted(c) ? `Conflicts with: ${conflicts.get(normalizeCombo(c))?.filter((x) => x !== a.id).join(", ")}` : undefined}>
                        {conflicted(c) && <AlertTriangle size={12} className="text-warning" />}
                        <Kbd combo={c} />
                        <button type="button" aria-label="Remove shortcut" onClick={() => setKeybinding(a.id, combos.filter((x) => x !== c))} className="text-muted opacity-0 group-hover:opacity-100">
                          <X size={11} />
                        </button>
                      </span>
                    ))}
                    {recording === a.id ? (
                      <Recorder
                        onCancel={() => setRecording(null)}
                        onDone={(combo) => {
                          setRecording(null);
                          if (!combos.map(normalizeCombo).includes(normalizeCombo(combo))) setKeybinding(a.id, [...combos, combo]);
                        }}
                      />
                    ) : (
                      <button type="button" onClick={() => setRecording(a.id)} className="rounded px-1.5 py-0.5 text-[11.5px] text-muted hover:bg-surface-2 hover:text-fg">
                        + Add
                      </button>
                    )}
                    {custom && (
                      <button type="button" aria-label="Reset to default" title="Reset to default" onClick={() => setKeybinding(a.id, null)} className="text-muted hover:text-fg">
                        <RotateCcw size={12} />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      ))}
    </div>
  );
}
