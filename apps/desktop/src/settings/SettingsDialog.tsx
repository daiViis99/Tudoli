import { useEffect } from "react";
import { Bot, Database, Mic, Keyboard, Palette, Plug, FolderGit2, Workflow, X } from "lucide-react";
import { useUi, type SettingsTab } from "../store/ui";
import { cn } from "../lib/format";
import { IconButton } from "../components/ui";
import { AppearanceTab } from "./AppearanceTab";
import { KeybindingsTab } from "./KeybindingsTab";
import { AgentsTab, ProjectsTab, WorkflowTab } from "./DataTabs";
import { DataTab, IntegrationsTab } from "./IntegrationsTab";
import { VoiceTab } from "./VoiceTab";

const TABS: { id: SettingsTab; label: string; icon: React.ReactNode }[] = [
  { id: "appearance", label: "Appearance", icon: <Palette size={15} /> },
  { id: "voice", label: "Voice", icon: <Mic size={15} /> },
  { id: "keybindings", label: "Shortcuts", icon: <Keyboard size={15} /> },
  { id: "workflow", label: "Workflow & fields", icon: <Workflow size={15} /> },
  { id: "projects", label: "Projects", icon: <FolderGit2 size={15} /> },
  { id: "agents", label: "Agents & permissions", icon: <Bot size={15} /> },
  { id: "integrations", label: "CLI & MCP", icon: <Plug size={15} /> },
  { id: "data", label: "Data", icon: <Database size={15} /> },
];

export function SettingsDialog() {
  const open = useUi((s) => s.settingsOpen);
  const tab = useUi((s) => s.settingsTab);
  const openSettings = useUi((s) => s.openSettings);
  const close = useUi((s) => s.closeSettings);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector("[data-recording-shortcut]")) close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, close]);

  if (!open) return null;
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/30 p-6 backdrop-blur-[2px]" onMouseDown={close}>
      <div
        role="dialog"
        aria-label="Settings"
        onMouseDown={(e) => e.stopPropagation()}
        className="animate-in flex h-[min(720px,88vh)] w-[min(980px,94vw)] overflow-hidden rounded-ui-lg border border-border bg-surface shadow-2xl shadow-black/30"
      >
        <nav className="flex w-[210px] shrink-0 flex-col gap-px border-r border-border bg-surface-2/40 p-2">
          <div className="px-2 pt-2 pb-3 text-[14px] font-semibold">Settings</div>
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => openSettings(t.id)}
              className={cn("flex h-8 items-center gap-2.5 rounded-ui-sm px-2 text-left text-[13px]", tab === t.id ? "bg-surface font-medium text-fg shadow-sm" : "text-muted hover:text-fg")}
            >
              {t.icon}
              {t.label}
            </button>
          ))}
        </nav>
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex h-12 shrink-0 items-center border-b border-border px-6">
            <h2 className="text-[14px] font-semibold">{TABS.find((t) => t.id === tab)?.label}</h2>
            <IconButton label="Close settings" className="ml-auto" onClick={close}>
              <X size={16} />
            </IconButton>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
            {tab === "appearance" && <AppearanceTab />}
            {tab === "voice" && <VoiceTab />}
            {tab === "keybindings" && <KeybindingsTab />}
            {tab === "workflow" && <WorkflowTab />}
            {tab === "projects" && <ProjectsTab />}
            {tab === "agents" && <AgentsTab />}
            {tab === "integrations" && <IntegrationsTab />}
            {tab === "data" && <DataTab />}
          </div>
        </div>
      </div>
    </div>
  );
}
