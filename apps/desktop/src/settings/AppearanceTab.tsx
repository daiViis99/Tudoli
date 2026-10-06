import { useState } from "react";
import { Check, Copy, Download, Palette, Plus, Trash2 } from "lucide-react";
import { usePrefs } from "../store/prefs";
import { toast } from "../store/toast";
import { allThemes, activeTheme, COLOR_LABELS, parseTheme, type Appearance, type Theme, type ThemeColors } from "../theme/themes";
import { Button, Section, Select, Switch } from "../components/ui";
import { cn, errorMessage } from "../lib/format";

const ACCENTS = ["#5b4ff5", "#2563eb", "#0891b2", "#059669", "#65a30d", "#d97706", "#dc2626", "#db2777", "#7c3aed", "#475569"];

function Segmented<T extends string>({ value, options, onChange }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <div className="inline-flex rounded-ui-sm bg-surface-2 p-0.5 text-[12.5px]">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          onClick={() => onChange(o.value)}
          className={cn("rounded-[calc(var(--radius)*0.5)] px-3 py-1", value === o.value ? "bg-surface text-fg shadow-sm" : "text-muted hover:text-fg")}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 py-2">
      <div>
        <div className="text-[13px]">{label}</div>
        {hint && <div className="text-[12px] text-muted">{hint}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

function ThemeCard({ theme, active, onClick }: { theme: Theme; active: boolean; onClick: () => void }) {
  const c = theme.colors;
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn("group w-full overflow-hidden rounded-ui border text-left transition-shadow", active ? "border-accent shadow-[0_0_0_2px_color-mix(in_srgb,var(--accent)_30%,transparent)]" : "border-border hover:shadow-md")}
    >
      <div className="flex h-16 gap-1.5 p-2" style={{ background: c.bg }}>
        <div className="w-1/4 rounded" style={{ background: c.surface2 }} />
        <div className="flex flex-1 flex-col gap-1 rounded p-1.5" style={{ background: c.surface, border: `1px solid ${c.border}` }}>
          <div className="h-1.5 w-3/4 rounded-full" style={{ background: c.text, opacity: 0.8 }} />
          <div className="h-1.5 w-1/2 rounded-full" style={{ background: c.muted, opacity: 0.6 }} />
          <div className="mt-auto flex gap-1">
            <div className="h-2 w-6 rounded-full" style={{ background: c.accent }} />
            <div className="h-2 w-3 rounded-full" style={{ background: c.agent }} />
          </div>
        </div>
      </div>
      <div className="flex items-center justify-between border-t border-border bg-surface px-2 py-1.5 text-[12px]">
        <span className="truncate">{theme.name}</span>
        {active && <Check size={13} className="text-accent" />}
      </div>
    </button>
  );
}

export function AppearanceTab() {
  const a = usePrefs((s) => s.appearance);
  const set = usePrefs((s) => s.setAppearance);
  const [editing, setEditing] = useState<Theme | null>(null);
  const themes = allThemes(a);
  const current = activeTheme(a);

  const pickTheme = (t: Theme) => {
    if (t.dark) set({ darkTheme: t.id, ...(a.mode === "light" ? { mode: "dark" } : {}) });
    else set({ lightTheme: t.id, ...(a.mode === "dark" ? { mode: "light" } : {}) });
  };

  const saveCustom = (t: Theme) => {
    const exists = a.customThemes.some((x) => x.id === t.id);
    const customThemes = exists ? a.customThemes.map((x) => (x.id === t.id ? t : x)) : [...a.customThemes, t];
    set({ customThemes, ...(t.dark ? { darkTheme: t.id } : { lightTheme: t.id }) });
  };

  const importTheme = () => {
    const json = window.prompt("Paste a theme JSON");
    if (!json) return;
    try {
      const t = parseTheme(json);
      saveCustom(t);
      toast(`Imported theme “${t.name}”`, "success");
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  const exportTheme = (t: Theme) => {
    const { name, dark, colors } = t;
    navigator.clipboard?.writeText(JSON.stringify({ name, dark, colors }, null, 2)).then(() => toast("Theme JSON copied", "success"));
  };

  return (
    <div className="space-y-8">
      <Section title="Theme">
        <Row label="Mode" hint="System follows your OS light/dark setting">
          <Segmented<Appearance["mode"]>
            value={a.mode}
            onChange={(mode) => set({ mode })}
            options={[
              { value: "system", label: "System" },
              { value: "light", label: "Light" },
              { value: "dark", label: "Dark" },
            ]}
          />
        </Row>
        {(["Light", "Dark"] as const).map((kind) => (
          <div key={kind} className="pt-2">
            <div className="mb-2 text-[12px] text-muted">{kind} themes</div>
            <div className="grid grid-cols-[repeat(auto-fill,minmax(130px,1fr))] gap-2">
              {themes
                .filter((t) => t.dark === (kind === "Dark"))
                .map((t) => (
                  <div key={t.id} className="relative">
                    <ThemeCard theme={t} active={(kind === "Dark" ? a.darkTheme : a.lightTheme) === t.id} onClick={() => pickTheme(t)} />
                    {!t.builtin && (
                      <div className="absolute top-1 right-1 flex gap-0.5">
                        <button type="button" aria-label="Edit theme" onClick={() => setEditing(t)} className="rounded bg-black/40 p-1 text-white">
                          <Palette size={11} />
                        </button>
                        <button
                          type="button"
                          aria-label="Delete theme"
                          onClick={() => set({ customThemes: a.customThemes.filter((x) => x.id !== t.id) })}
                          className="rounded bg-black/40 p-1 text-white"
                        >
                          <Trash2 size={11} />
                        </button>
                      </div>
                    )}
                  </div>
                ))}
            </div>
          </div>
        ))}
        <div className="flex flex-wrap gap-2 pt-3">
          <Button size="sm" variant="outline" icon={<Plus size={13} />} onClick={() => setEditing({ ...current, id: `custom-${Date.now().toString(36)}`, name: `${current.name} (custom)`, builtin: false })}>
            Customize current theme
          </Button>
          <Button size="sm" variant="outline" icon={<Download size={13} />} onClick={importTheme}>
            Import JSON
          </Button>
          <Button size="sm" variant="outline" icon={<Copy size={13} />} onClick={() => exportTheme(current)}>
            Export current
          </Button>
        </div>
        {editing && <ThemeEditor theme={editing} onCancel={() => setEditing(null)} onSave={(t) => (saveCustom(t), setEditing(null))} />}
      </Section>

      <Section title="Accent color">
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => set({ accent: null })}
            className={cn("h-7 rounded-full border px-3 text-[12px]", !a.accent ? "border-accent text-fg" : "border-border text-muted")}
          >
            Theme default
          </button>
          {ACCENTS.map((c) => (
            <button
              key={c}
              type="button"
              aria-label={`Accent ${c}`}
              onClick={() => set({ accent: c })}
              className={cn("h-7 w-7 rounded-full border-2", a.accent === c ? "border-fg" : "border-transparent")}
              style={{ background: c }}
            />
          ))}
          <label className="relative h-7 w-7 cursor-pointer overflow-hidden rounded-full border border-border" title="Custom color">
            <input type="color" value={a.accent ?? current.colors.accent} onChange={(e) => set({ accent: e.target.value })} className="absolute -inset-2 h-12 w-12 cursor-pointer" />
          </label>
        </div>
      </Section>

      <Section title="Layout & typography">
        <Row label="Font">
          <Segmented<Appearance["font"]>
            value={a.font}
            onChange={(font) => set({ font })}
            options={[
              { value: "inter", label: "Inter" },
              { value: "system", label: "System" },
              { value: "mono", label: "Mono" },
            ]}
          />
        </Row>
        <Row label="Font size" hint={`${a.fontSize}px`}>
          <input type="range" min={12} max={17} step={0.5} value={a.fontSize} onChange={(e) => set({ fontSize: Number(e.target.value) })} className="w-40 accent-[var(--accent)]" />
        </Row>
        <Row label="Density">
          <Segmented<Appearance["density"]>
            value={a.density}
            onChange={(density) => set({ density })}
            options={[
              { value: "compact", label: "Compact" },
              { value: "comfortable", label: "Comfortable" },
              { value: "spacious", label: "Spacious" },
            ]}
          />
        </Row>
        <Row label="Corner radius" hint={`${a.radius}px`}>
          <input type="range" min={0} max={16} value={a.radius} onChange={(e) => set({ radius: Number(e.target.value) })} className="w-40 accent-[var(--accent)]" />
        </Row>
        <Row label="Show task references" hint="e.g. WEB-12 next to titles">
          <Switch checked={a.showRefs} onChange={(showRefs) => set({ showRefs })} />
        </Row>
        <Row label="Week starts on">
          <Select<"0" | "1">
            value={String(a.weekStartsOn) as "0" | "1"}
            onChange={(v) => set({ weekStartsOn: Number(v) as 0 | 1 })}
            options={[
              { value: "1", label: "Monday" },
              { value: "0", label: "Sunday" },
            ]}
          />
        </Row>
        <Row label="Calendar scrolls to" hint="Start of your working day">
          <Select<string>
            value={String(a.dayStartHour)}
            onChange={(v) => set({ dayStartHour: Number(v) })}
            options={Array.from({ length: 13 }, (_, i) => ({ value: String(i + 5), label: `${String(i + 5).padStart(2, "0")}:00` }))}
          />
        </Row>
      </Section>
    </div>
  );
}

function ThemeEditor({ theme, onSave, onCancel }: { theme: Theme; onSave: (t: Theme) => void; onCancel: () => void }) {
  const [t, setT] = useState(theme);
  const setColor = (k: keyof ThemeColors, v: string) => setT({ ...t, colors: { ...t.colors, [k]: v } });
  return (
    <div className="mt-4 rounded-ui border border-border bg-bg p-4">
      <div className="mb-3 flex items-center gap-3">
        <input value={t.name} onChange={(e) => setT({ ...t, name: e.target.value })} className="h-8 flex-1 rounded-ui-sm border border-border bg-surface px-2 text-[13px] outline-none" aria-label="Theme name" />
        <label className="flex items-center gap-2 text-[12.5px] text-muted">
          Dark <Switch checked={t.dark} onChange={(dark) => setT({ ...t, dark })} />
        </label>
      </div>
      <div className="grid grid-cols-2 gap-x-6 gap-y-1.5 sm:grid-cols-3">
        {(Object.keys(COLOR_LABELS) as (keyof ThemeColors)[]).map((k) => (
          <label key={k} className="flex items-center gap-2 text-[12.5px]">
            <input type="color" value={t.colors[k]} onChange={(e) => setColor(k, e.target.value)} className="h-6 w-8 cursor-pointer rounded border border-border bg-transparent" />
            {COLOR_LABELS[k]}
          </label>
        ))}
      </div>
      <div className="mt-4 flex justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button size="sm" variant="primary" onClick={() => onSave(t)}>
          Save theme
        </Button>
      </div>
    </div>
  );
}
