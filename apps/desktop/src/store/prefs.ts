// User preferences (appearance, keybindings) persisted in the Tudoli database settings so
// they follow the database, with the UI updating instantly.

import { create } from "zustand";
import { call } from "../api/client";
import { DEFAULT_APPEARANCE, type Appearance } from "../theme/themes";

interface PrefsState {
  loaded: boolean;
  appearance: Appearance;
  keybindings: Record<string, string[]>;
  load: () => Promise<void>;
  setAppearance: (patch: Partial<Appearance>) => void;
  setKeybinding: (action: string, keys: string[] | null) => void;
  resetKeybindings: () => void;
}

let saveTimer: number | undefined;
function save(key: string, value: unknown) {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => {
    call("set_setting", { key, value }).catch((e) => console.error("saving setting failed", e));
  }, 250);
}

export const usePrefs = create<PrefsState>((set, get) => ({
  loaded: false,
  appearance: DEFAULT_APPEARANCE,
  keybindings: {},
  load: async () => {
    try {
      const settings = await call<Record<string, unknown>>("get_settings");
      const appearance = { ...DEFAULT_APPEARANCE, ...((settings["ui.appearance"] as Partial<Appearance>) ?? {}) };
      const keybindings = (settings["ui.keybindings"] as Record<string, string[]>) ?? {};
      set({ appearance, keybindings, loaded: true });
    } catch (e) {
      console.error("loading settings failed", e);
      set({ loaded: true });
    }
  },
  setAppearance: (patch) => {
    const appearance = { ...get().appearance, ...patch };
    set({ appearance });
    save("ui.appearance", appearance);
  },
  setKeybinding: (action, keys) => {
    const keybindings = { ...get().keybindings };
    if (keys === null) delete keybindings[action];
    else keybindings[action] = keys;
    set({ keybindings });
    call("set_setting", { key: "ui.keybindings", value: keybindings }).catch(console.error);
  },
  resetKeybindings: () => {
    set({ keybindings: {} });
    call("set_setting", { key: "ui.keybindings", value: null }).catch(console.error);
  },
}));
