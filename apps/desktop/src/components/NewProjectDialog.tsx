import { useState } from "react";
import { FolderGit2, X } from "lucide-react";
import { call } from "../api/client";
import { useProjectTemplates } from "../api/hooks";
import type { Project } from "../api/types";
import { queryClient } from "../lib/queryClient";
import { errorMessage, cn } from "../lib/format";
import { ProjectIcon } from "../lib/projectIcon";
import { toast } from "../store/toast";
import { useUi } from "../store/ui";
import { Button, IconButton, Input } from "./ui";

/** New project: pick what it is for — the template adds fitting statuses, fields and starter tasks. */
export function NewProjectDialog() {
  const open = useUi((s) => s.newProjectOpen);
  const setOpen = useUi((s) => s.setNewProjectOpen);
  const setNav = useUi((s) => s.setNav);
  const { data: templates = [] } = useProjectTemplates();
  const [template, setTemplate] = useState("personal");
  const [name, setName] = useState("");
  const [repo, setRepo] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  if (!open) return null;
  const tpl = templates.find((t) => t.id === template);
  const close = () => {
    setOpen(false);
    setName("");
    setRepo("");
    setError(null);
  };

  const create = async () => {
    setBusy(true);
    setError(null);
    try {
      const p = await call<Project>("create_project", {
        name: name.trim(),
        template: tpl?.id === "code" ? undefined : tpl?.id,
        repo_path: tpl?.repo && repo.trim() ? repo.trim() : undefined,
      });
      await queryClient.invalidateQueries({ queryKey: ["tudoli"] });
      setNav({ kind: "project", key: p.key });
      toast(`Created ${p.name}`, "success");
      close();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-40 flex items-start justify-center bg-black/30 p-6 pt-[10vh] backdrop-blur-[2px]" onMouseDown={close}>
      <div role="dialog" aria-label="New project" onMouseDown={(e) => e.stopPropagation()} className="animate-in flex max-h-[80vh] w-[min(640px,94vw)] flex-col rounded-ui-lg border border-border bg-surface shadow-2xl shadow-black/30">
        <div className="flex items-center gap-2 border-b border-border px-5 py-3">
          <FolderGit2 size={16} className="text-accent" />
          <h2 className="flex-1 text-[14px] font-semibold">New project</h2>
          <IconButton label="Close" onClick={close}>
            <X size={16} />
          </IconButton>
        </div>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-5 py-4">
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4" role="radiogroup" aria-label="Template">
            {templates.map((t) => (
              <button
                key={t.id}
                type="button"
                role="radio"
                aria-checked={t.id === template}
                onClick={() => setTemplate(t.id)}
                className={cn("flex flex-col items-start gap-1 rounded-ui border p-2.5 text-left text-[12.5px] transition-colors", t.id === template ? "border-accent bg-accent/10" : "border-border hover:bg-surface-2")}
              >
                <ProjectIcon project={{ icon: t.icon, repo_path: null, color: t.color }} size={16} />
                <span className="font-medium">{t.name}</span>
              </button>
            ))}
          </div>
          {tpl && (
            <div className="space-y-1 rounded-ui bg-surface-2/60 px-3 py-2 text-[12.5px] text-muted">
              <div>{tpl.description}</div>
              {tpl.statuses.length > 0 && <div>Extra statuses: {tpl.statuses.join(", ")}</div>}
              {tpl.fields.length > 0 && <div>Fields: {tpl.fields.join(", ")}</div>}
              {tpl.starters.length > 0 && <div>Starter tasks: {tpl.starters.join(", ")}</div>}
            </div>
          )}
          <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder={tpl?.repo ? "Project name" : "Name, e.g. Summer in Italy"} aria-label="Name" onKeyDown={(e) => e.key === "Enter" && name.trim() && !busy && void create()} />
          {tpl?.repo && <Input value={repo} onChange={(e) => setRepo(e.target.value)} placeholder="Repository folder (optional) — lets agents read your code" aria-label="Repository folder" className="font-mono" />}
          {error && <div className="rounded-ui-sm bg-danger/10 px-3 py-2 text-[12.5px] text-danger">{error}</div>}
        </div>
        <div className="flex items-center gap-3 border-t border-border px-5 py-3">
          <Button className="ml-auto" variant="outline" onClick={close}>
            Cancel
          </Button>
          <Button variant="primary" disabled={busy || !name.trim()} onClick={create}>
            Create project
          </Button>
        </div>
      </div>
    </div>
  );
}
