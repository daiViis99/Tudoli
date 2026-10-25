import { create } from "zustand";
import { call, native } from "../api/client";
import type { Nav } from "./ui";
import { navKey, useUi } from "./ui";
import { usePrefs } from "./prefs";
import { usePlanner } from "./planner";
import { queryClient } from "../lib/queryClient";
import { toast } from "./toast";
import { DEFAULT_VOICE_CONFIG, type VoiceAction, type VoiceCommandResult, type VoiceConfig, type VoiceOutcome, type VoiceUiAction } from "../api/types";
import { speak, startRecording, stopSpeaking, voiceSupported, type Recording } from "../voice/engine";
import { errorMessage } from "../lib/format";

export type VoicePhase = "idle" | "recording" | "processing" | "confirming";

interface VoiceState {
  config: VoiceConfig;
  hasKey: boolean;
  phase: VoicePhase;
  panelOpen: boolean;
  transcript: string;
  reply: string;
  actions: VoiceAction[];
  pending: { summary: string } | null;
  error: string | null;
  sessionId: string;
  loadConfig: (settings: Record<string, unknown>) => void;
  refreshKey: () => Promise<void>;
  start: () => Promise<void>;
  stop: () => Promise<void>;
  toggle: () => Promise<void>;
  sendText: (text: string) => Promise<void>;
  confirm: (approve: boolean) => Promise<void>;
  newConversation: () => void;
  closePanel: () => void;
}

let recording: Recording | null = null;

function parseNav(view: string): Nav | null {
  const v = view.trim().toLowerCase();
  const simple: Record<string, Nav> = {
    inbox: { kind: "inbox" },
    today: { kind: "today" },
    upcoming: { kind: "upcoming" },
    calendar: { kind: "calendar" },
    all: { kind: "all" },
    queue: { kind: "queue" },
    review: { kind: "review" },
    runs: { kind: "runs" },
    habits: { kind: "habits" },
    activity: { kind: "activity" },
  };
  if (simple[v]) return simple[v];
  if (v.startsWith("project:")) return { kind: "project", key: view.slice(8).trim().toUpperCase() };
  if (v.startsWith("tag:")) return { kind: "tag", name: view.slice(4).trim() };
  return null;
}

function applyUi(actions: VoiceUiAction[]) {
  for (const a of actions) {
    if (a.kind === "navigate") {
      const nav = parseNav(String(a.value));
      if (nav) useUi.getState().setNav(nav);
    } else if (a.kind === "track_plan" && typeof a.value === "object") {
      usePlanner.getState().track(a.value.task, a.value.run);
    } else if (a.kind === "open_day_plan") {
      useUi.getState().openDayPlan(String(a.value ?? "today"));
    } else if (a.kind === "open_task") {
      useUi.getState().select(String(a.value).toUpperCase());
    } else if (a.kind === "set_theme") {
      const mode = String(a.value) as "light" | "dark" | "system";
      if (["light", "dark", "system"].includes(mode)) usePrefs.getState().setAppearance({ mode });
    }
  }
}

function currentContext() {
  const ui = useUi.getState();
  const nav = ui.nav;
  const project = nav.kind === "project" ? nav.key : nav.kind === "inbox" ? "INBOX" : undefined;
  return { project, view: navKey(nav), selected: ui.selected ?? undefined };
}

export const useVoice = create<VoiceState>((set, get) => {
  const finish = (res: VoiceCommandResult | { outcome: VoiceOutcome }) => {
    const outcome = res.outcome;
    const transcript = "transcript" in res ? res.transcript : undefined;
    if (!outcome) {
      set({ phase: "idle", transcript: transcript ?? "", reply: "", error: transcript === "" ? "I didn't catch anything — try again." : null });
      return;
    }
    applyUi(outcome.ui);
    void queryClient.invalidateQueries({ queryKey: ["tudoli"] });
    if (outcome.status === "confirm") {
      set({ phase: "confirming", transcript: transcript ?? get().transcript, actions: outcome.actions, pending: { summary: outcome.pending.summary }, reply: "", error: null });
      return;
    }
    set({ phase: "idle", transcript: transcript ?? get().transcript, reply: outcome.text, actions: outcome.actions, pending: null, error: null });
    if (get().config.speak_replies) void speak(outcome.text, get().config);
  };

  const run = async <T,>(fn: () => Promise<T>, onOk: (v: T) => void) => {
    set({ phase: "processing", error: null, panelOpen: true });
    try {
      onOk(await fn());
    } catch (e) {
      set({ phase: "idle", error: errorMessage(e) });
    }
  };

  return {
    config: DEFAULT_VOICE_CONFIG,
    hasKey: false,
    phase: "idle",
    panelOpen: false,
    transcript: "",
    reply: "",
    actions: [],
    pending: null,
    error: null,
    sessionId: crypto.randomUUID(),

    loadConfig: (settings) => set({ config: { ...DEFAULT_VOICE_CONFIG, ...((settings["voice.config"] as Partial<VoiceConfig>) ?? {}) } }),

    refreshKey: async () => {
      try {
        const r = await call<{ has_key: boolean }>("voice_key_status");
        set({ hasKey: r.has_key });
      } catch {
        set({ hasKey: false });
      }
    },

    start: async () => {
      const s = get();
      if (!s.config.enabled || s.phase === "recording" || s.phase === "processing") return;
      if (!voiceSupported()) {
        set({ panelOpen: true, error: "This browser/webview cannot record audio." });
        return;
      }
      if (!s.hasKey) {
        set({ panelOpen: true, error: "Add your OpenAI API key in Settings → Voice first." });
        return;
      }
      stopSpeaking();
      try {
        recording = await startRecording();
        set({ phase: "recording", panelOpen: true, error: null, reply: "", transcript: "", actions: [], pending: null });
      } catch (e) {
        recording = null;
        set({ phase: "idle", panelOpen: true, error: `Microphone unavailable: ${errorMessage(e)}` });
      }
    },

    stop: async () => {
      const rec = recording;
      if (!rec || get().phase !== "recording") return;
      recording = null;
      set({ phase: "processing" });
      try {
        const clip = await rec.stop();
        if (clip.ms < 400) {
          set({ phase: "idle", error: "Too short — hold the key while you speak." });
          return;
        }
        await run(
          () => call<VoiceCommandResult>("voice_command", { session_id: get().sessionId, audio_b64: clip.base64, mime: clip.mime, context: currentContext() }),
          finish,
        );
      } catch (e) {
        set({ phase: "idle", error: errorMessage(e) });
      }
    },

    toggle: async () => {
      if (get().phase === "recording") await get().stop();
      else await get().start();
    },

    sendText: async (text) => {
      if (!text.trim() || !get().config.enabled) return;
      stopSpeaking();
      set({ transcript: text.trim(), reply: "", actions: [], pending: null });
      await run(() => call<VoiceCommandResult>("voice_command", { session_id: get().sessionId, text, context: currentContext() }), finish);
    },

    confirm: async (approve) => {
      await run(() => call<{ outcome: VoiceOutcome }>("voice_confirm", { session_id: get().sessionId, approve }), finish);
    },

    newConversation: () => {
      stopSpeaking();
      void call("voice_reset", { session_id: get().sessionId }).catch(() => {});
      set({ sessionId: crypto.randomUUID(), transcript: "", reply: "", actions: [], pending: null, error: null, phase: "idle" });
    },

    closePanel: () => {
      recording?.cancel();
      recording = null;
      stopSpeaking();
      set({ panelOpen: false, phase: get().phase === "recording" ? "idle" : get().phase });
    },
  };
});

/** Save voice settings and (un)register the global shortcut. */
export async function saveVoiceConfig(patch: Partial<VoiceConfig>): Promise<void> {
  const next = { ...useVoice.getState().config, ...patch };
  useVoice.setState({ config: next });
  await call("set_setting", { key: "voice.config", value: next });
  try {
    await native("voice_apply");
  } catch (e) {
    toast(errorMessage(e), "error");
  }
}
