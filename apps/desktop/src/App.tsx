import { useEffect } from "react";
import { onDatabaseChange, onNativeEvent } from "./api/client";
import { invalidateAll } from "./api/hooks";
import type { DueReminder } from "./api/types";
import { CommandPalette } from "./components/CommandPalette";
import { Sidebar } from "./components/Sidebar";
import { TaskDetailPanel } from "./components/TaskDetail";
import { Toaster } from "./components/Toaster";
import { useKeybindings } from "./keys/useKeybindings";
import { queryClient } from "./lib/queryClient";
import { SettingsDialog } from "./settings/SettingsDialog";
import { usePrefs } from "./store/prefs";
import { toast } from "./store/toast";
import { useUi } from "./store/ui";
import { applyAppearance } from "./theme/themes";
import { MainView } from "./views/MainView";
import { VoicePanel } from "./components/VoicePanel";
import { DayPlanDialog } from "./components/DayPlanDialog";
import { NewProjectDialog } from "./components/NewProjectDialog";
import { PlanDialog } from "./components/PlanDialog";
import { PlannerStatus } from "./components/PlannerStatus";
import { startPlannerWatch } from "./store/planner";
import { useVoice } from "./store/voice";
import { useVoicePtt } from "./voice/useVoicePtt";
import { useSettings } from "./api/hooks";
import { native } from "./api/client";

export default function App() {
  const appearance = usePrefs((s) => s.appearance);
  const loaded = usePrefs((s) => s.loaded);
  const load = usePrefs((s) => s.load);
  const collapsed = useUi((s) => s.sidebarCollapsed);
  useKeybindings();
  useVoicePtt();
  const { data: settings } = useSettings();

  useEffect(() => {
    void load();
  }, [load]);

  // Voice settings live in the database; the key status in the keychain.
  useEffect(() => {
    if (settings) useVoice.getState().loadConfig(settings);
  }, [settings]);
  useEffect(() => {
    void useVoice.getState().refreshKey();
    void native("voice_apply").catch(() => {});
  }, []);

  // Apply theme now and whenever the OS switches light/dark.
  useEffect(() => {
    applyAppearance(appearance);
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => applyAppearance(appearance, mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [appearance]);

  // Live updates: agents (CLI / MCP) write to the same database.
  useEffect(() => onDatabaseChange(() => void invalidateAll(queryClient)), []);

  useEffect(
    () =>
      onNativeEvent<DueReminder>("reminder", (r) =>
        toast(`⏰ ${r.task.ref} ${r.task.title}`, "info", { label: "Open", run: () => useUi.getState().select(r.task.ref) }),
      ),
    [],
  );
  useEffect(() => startPlannerWatch(), []);
  useEffect(() => onNativeEvent("quick-add", () => useUi.getState().focusQuickAdd()), []);

  return (
    <div className="flex h-full bg-bg text-fg" style={{ visibility: loaded ? "visible" : "hidden" }}>
      {!collapsed && <Sidebar />}
      <main className="flex min-w-0 flex-1">
        <MainView />
        <TaskDetailPanel />
      </main>
      <CommandPalette />
      <SettingsDialog />
      <NewProjectDialog />
      <DayPlanDialog />
      <PlanDialog />
      <PlannerStatus />
      <VoicePanel />
      <Toaster />
    </div>
  );
}
