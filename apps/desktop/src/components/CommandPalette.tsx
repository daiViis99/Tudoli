import { useEffect, useState } from "react";
import { Command } from "cmdk";
import { CheckCircle2, FolderGit2, Hash, Layers, Search, Zap } from "lucide-react";
import { useProjects, useTags, useTasks, useViews } from "../api/hooks";
import { ACTIONS, effectiveBindings } from "../keys/actions";
import { usePrefs } from "../store/prefs";
import { useUi } from "../store/ui";
import { Kbd } from "./ui";
import { StatusIcon } from "./TaskBits";

const itemClass =
  "flex cursor-default items-center gap-2.5 rounded-ui-sm px-2.5 py-2 text-[13px] text-fg data-[selected=true]:bg-surface-2 aria-selected:bg-surface-2";

export function CommandPalette() {
  const open = useUi((s) => s.paletteOpen);
  const setOpen = useUi((s) => s.setPalette);
  const setNav = useUi((s) => s.setNav);
  const select = useUi((s) => s.select);
  const overrides = usePrefs((s) => s.keybindings);
  const bindings = effectiveBindings(overrides);
  const [query, setQuery] = useState("");
  const { data: projects = [] } = useProjects();
  const { data: tags = [] } = useTags();
  const { data: views = [] } = useViews();
  const { data: tasks = [] } = useTasks({ search: query, include_closed: true, limit: 12, sort: "updated" }, open && query.trim().length > 1);

  useEffect(() => {
    if (!open) setQuery("");
  }, [open]);

  if (!open) return null;

  const run = (fn: () => void) => {
    setOpen(false);
    window.setTimeout(fn, 0);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/25 pt-[14vh] backdrop-blur-[2px]" onMouseDown={() => setOpen(false)}>
      <div className="animate-in w-[min(640px,92vw)]" onMouseDown={(e) => e.stopPropagation()}>
        <Command
          label="Command palette"
          loop
          className="overflow-hidden rounded-ui-lg border border-border bg-surface shadow-2xl shadow-black/25"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.preventDefault();
              setOpen(false);
            }
          }}
        >
          <div className="flex items-center gap-2 border-b border-border px-4">
            <Search size={16} className="text-muted" />
            <Command.Input
              autoFocus
              value={query}
              onValueChange={setQuery}
              placeholder="Type a command or search tasks…"
              className="h-12 flex-1 bg-transparent text-[15px] text-fg outline-none placeholder:text-muted/70"
            />
            <Kbd combo="escape" />
          </div>
          <Command.List className="max-h-[52vh] overflow-y-auto p-1.5">
            <Command.Empty className="px-3 py-8 text-center text-[13px] text-muted">No results.</Command.Empty>
            {tasks.length > 0 && (
              <Command.Group heading="Tasks" className="[&_[cmdk-group-heading]]:px-2.5 [&_[cmdk-group-heading]]:py-1.5 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:uppercase [&_[cmdk-group-heading]]:tracking-wider [&_[cmdk-group-heading]]:text-muted">
                {tasks.map((t) => (
                  <Command.Item key={t.id} value={`task ${t.ref} ${t.title}`} className={itemClass} onSelect={() => run(() => select(t.ref))}>
                    <StatusIcon category={t.category} />
                    <span className="w-16 font-mono text-[11px] text-muted">{t.ref}</span>
                    <span className="flex-1 truncate">{t.title}</span>
                  </Command.Item>
                ))}
              </Command.Group>
            )}
            {(["General", "Navigation", "Task", "View"] as const).map((section) => (
              <Command.Group
                key={section}
                heading={section}
                className="[&_[cmdk-group-heading]]:px-2.5 [&_[cmdk-group-heading]]:py-1.5 [&_[cmdk-group-heading]]:text-[11px] [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:uppercase [&_[cmdk-group-heading]]:tracking-wider [&_[cmdk-group-heading]]:text-muted"
              >
                {ACTIONS.filter((a) => a.section === section && a.id !== "palette.open" && (!a.enabled || a.enabled())).map((a) => (
                  <Command.Item key={a.id} value={`${a.title} ${a.id}`} className={itemClass} onSelect={() => run(() => void a.run())}>
                    {section === "Task" ? <CheckCircle2 size={15} className="text-muted" /> : <Zap size={15} className="text-muted" />}
                    <span className="flex-1">{a.title}</span>
                    {bindings[a.id]?.[0] && <Kbd combo={bindings[a.id][0]} />}
                  </Command.Item>
                ))}
                {section === "Navigation" && (
                  <>
                    {projects.map((p) => (
                      <Command.Item key={`p${p.id}`} value={`project ${p.name} ${p.key}`} className={itemClass} onSelect={() => run(() => setNav({ kind: "project", key: p.key }))}>
                        <FolderGit2 size={15} style={{ color: p.color ?? undefined }} className="text-muted" />
                        <span className="flex-1">Go to {p.name}</span>
                        <span className="font-mono text-[11px] text-muted">{p.key}</span>
                      </Command.Item>
                    ))}
                    {views.map((v) => (
                      <Command.Item key={`v${v.id}`} value={`view ${v.name}`} className={itemClass} onSelect={() => run(() => setNav({ kind: "view", id: v.id }))}>
                        <Layers size={15} className="text-muted" />
                        <span className="flex-1">Open view: {v.name}</span>
                      </Command.Item>
                    ))}
                    {tags.map((t) => (
                      <Command.Item key={`t${t.id}`} value={`tag ${t.name}`} className={itemClass} onSelect={() => run(() => setNav({ kind: "tag", name: t.name }))}>
                        <Hash size={15} className="text-muted" />
                        <span className="flex-1">{t.name}</span>
                        <span className="text-[11px] text-muted">{t.open_tasks}</span>
                      </Command.Item>
                    ))}
                  </>
                )}
              </Command.Group>
            ))}
          </Command.List>
        </Command>
      </div>
    </div>
  );
}
