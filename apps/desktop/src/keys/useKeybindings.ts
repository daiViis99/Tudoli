import { useEffect } from "react";
import { usePrefs } from "../store/prefs";
import { useUi } from "../store/ui";
import { ACTIONS, effectiveBindings } from "./actions";
import { chordFromEvent, isTypingTarget, normalizeCombo } from "./keymap";

const SEQUENCE_TIMEOUT = 900;

/** Global keyboard handler dispatching to the action registry (supports "g i" sequences). */
export function useKeybindings() {
  const overrides = usePrefs((s) => s.keybindings);

  useEffect(() => {
    const bindings = effectiveBindings(overrides);
    const table = new Map<string, string>(); // combo -> action id
    for (const [id, combos] of Object.entries(bindings)) {
      for (const c of combos) table.set(normalizeCombo(c), id);
    }
    const prefixes = new Set([...table.keys()].filter((k) => k.includes(" ")).map((k) => k.split(" ")[0]));
    let pending: string | null = null;
    let timer: number | undefined;

    const handler = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return;
      const ui = useUi.getState();
      // Dialogs (palette/settings) handle their own keys.
      if (ui.paletteOpen || ui.settingsOpen) {
        if (!(e.key === "k" && (e.metaKey || e.ctrlKey))) return;
      }
      if (document.querySelector("[data-recording-shortcut]")) return;
      const chord = chordFromEvent(e);
      if (!chord) return;
      const typing = isTypingTarget(e.target);

      const combo = pending ? `${pending} ${chord}` : chord;
      window.clearTimeout(timer);
      const id = table.get(combo) ?? (pending ? table.get(chord) : undefined);
      pending = null;

      if (id) {
        const action = ACTIONS.find((a) => a.id === id);
        if (!action) return;
        if (typing && !action.global && !chord.startsWith("mod+")) return;
        if (action.enabled && !action.enabled()) return;
        e.preventDefault();
        void action.run();
        return;
      }
      if (!typing && prefixes.has(chord)) {
        pending = chord;
        timer = window.setTimeout(() => (pending = null), SEQUENCE_TIMEOUT);
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", handler);
    return () => {
      window.removeEventListener("keydown", handler);
      window.clearTimeout(timer);
    };
  }, [overrides]);
}
