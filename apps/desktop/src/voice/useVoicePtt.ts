import { useEffect } from "react";
import { onNativeEvent } from "../api/client";
import { canonicalChord, chordFromEvent } from "../keys/keymap";
import { useVoice } from "../store/voice";

/** Hold-to-talk: in-window key chord (press = start, release = send) and the global shortcut event. */
export function useVoicePtt() {
  const enabled = useVoice((s) => s.config.enabled);
  const pttKey = useVoice((s) => s.config.ptt_key);

  useEffect(() => {
    if (!enabled) return;
    const want = canonicalChord(pttKey);
    const mainKey = want.split("+").pop() ?? "";
    let holding = false;

    const onDown = (e: KeyboardEvent) => {
      if (e.repeat || holding || e.isComposing) return;
      if (document.querySelector("[data-recording-shortcut]")) return;
      if (chordFromEvent(e) !== want) return;
      e.preventDefault();
      holding = true;
      void useVoice.getState().start();
    };
    const onUp = (e: KeyboardEvent) => {
      if (!holding) return;
      const key = e.key === " " ? "space" : e.key.toLowerCase();
      const isModifier = ["control", "meta", "alt", "shift"].includes(key);
      if (key === mainKey || isModifier) {
        holding = false;
        void useVoice.getState().stop();
      }
    };
    const onBlur = () => {
      if (holding) {
        holding = false;
        void useVoice.getState().stop();
      }
    };
    window.addEventListener("keydown", onDown, true);
    window.addEventListener("keyup", onUp, true);
    window.addEventListener("blur", onBlur);

    let globalHeld = false;
    const off = onNativeEvent<{ pressed: boolean }>("voice-ptt", ({ pressed }) => {
      if (pressed && !globalHeld) {
        globalHeld = true;
        void useVoice.getState().start();
      } else if (!pressed && globalHeld) {
        globalHeld = false;
        void useVoice.getState().stop();
      }
    });
    return () => {
      window.removeEventListener("keydown", onDown, true);
      window.removeEventListener("keyup", onUp, true);
      window.removeEventListener("blur", onBlur);
      off();
    };
  }, [enabled, pttKey]);
}
