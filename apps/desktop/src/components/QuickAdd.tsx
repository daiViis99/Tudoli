import { useEffect, useMemo, useRef, useState } from "react";
import { CornerDownLeft, Plus } from "lucide-react";
import { call } from "../api/client";
import { useQuickAdd } from "../api/hooks";
import type { QuickAdd as QuickAddResult, TokenKind } from "../api/types";
import { useUi } from "../store/ui";
import { cn, describeRecurrence, formatWhen } from "../lib/format";
import { Kbd } from "./ui";

const TOKEN_STYLE: Record<TokenKind, string> = {
  tag: "text-agent bg-agent/12",
  priority: "text-danger bg-danger/12",
  due: "text-warning bg-warning/12",
  project: "text-info bg-info/12",
  recurrence: "text-success bg-success/12",
  assignee: "text-accent bg-accent/12",
};

/** Slice a string by UTF-16 offsets (what the core reports). */
function slice16(s: string, start: number, end?: number) {
  return s.slice(start, end);
}

export function QuickAdd({ defaults, placeholder }: { defaults: { project?: string; tags?: string[]; assignee?: string; due?: string }; placeholder?: string }) {
  const [text, setText] = useState("");
  const [parsed, setParsed] = useState<QuickAddResult | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const mirror = useRef<HTMLDivElement>(null);
  const focusTick = useUi((s) => s.quickAddFocus);
  const select = useUi((s) => s.select);
  const add = useQuickAdd();

  useEffect(() => {
    if (focusTick) input.current?.focus();
  }, [focusTick]);

  useEffect(() => {
    if (!text.trim()) {
      setParsed(null);
      return;
    }
    let cancelled = false;
    const id = window.setTimeout(() => {
      call<QuickAddResult>("parse_quick_add", { text })
        .then((r) => !cancelled && setParsed(r))
        .catch(() => {});
    }, 60);
    return () => {
      cancelled = true;
      window.clearTimeout(id);
    };
  }, [text]);

  const segments = useMemo(() => {
    if (!parsed || !text) return [{ text, kind: null as TokenKind | null }];
    const out: { text: string; kind: TokenKind | null }[] = [];
    let pos = 0;
    for (const t of [...parsed.tokens].sort((a, b) => a.start - b.start)) {
      if (t.start > text.length) break;
      if (t.start > pos) out.push({ text: slice16(text, pos, t.start), kind: null });
      out.push({ text: slice16(text, t.start, t.end), kind: t.kind });
      pos = t.end;
    }
    if (pos < text.length) out.push({ text: slice16(text, pos), kind: null });
    return out;
  }, [parsed, text]);

  const submit = async () => {
    if (!text.trim()) return;
    // Tokens typed by the user win over the current view's defaults.
    const p = await call<QuickAddResult>("parse_quick_add", { text }).catch(() => null);
    add.mutate(
      {
        text,
        project: p?.project ? undefined : defaults.project,
        tags: defaults.tags,
        assignee: p?.assignee ? undefined : defaults.assignee,
        due: p?.due ? undefined : defaults.due,
      },
      {
        onSuccess: (task) => {
          setText("");
          setParsed(null);
          select(task.ref);
        },
      },
    );
  };

  const syncScroll = () => {
    if (mirror.current && input.current) mirror.current.scrollLeft = input.current.scrollLeft;
  };

  const chips: { label: string; kind: TokenKind }[] = [];
  if (parsed) {
    if (parsed.project) chips.push({ label: `^${parsed.project.toUpperCase()}`, kind: "project" });
    if (parsed.priority && parsed.priority !== "none") chips.push({ label: parsed.priority, kind: "priority" });
    if (parsed.due_preview) chips.push({ label: formatWhen(parsed.due_preview.at, parsed.due_preview.all_day), kind: "due" });
    if (parsed.recurrence) chips.push({ label: describeRecurrence(parsed.recurrence), kind: "recurrence" });
    if (parsed.assignee) chips.push({ label: parsed.assignee === "agent:*" ? "any agent" : parsed.assignee.replace("agent:", ""), kind: "assignee" });
    for (const t of parsed.tags) chips.push({ label: `#${t}`, kind: "tag" });
  }

  return (
    <div className="px-4 pt-3 pb-2">
      <div
        className={cn(
          "group flex items-center gap-2 rounded-ui border border-border bg-surface px-3 transition-colors focus-within:border-accent/50 focus-within:shadow-[0_0_0_3px_color-mix(in_srgb,var(--accent)_12%,transparent)]",
        )}
      >
        <Plus size={16} className="shrink-0 text-muted" />
        <div className="relative h-10 min-w-0 flex-1">
          <div
            ref={mirror}
            aria-hidden
            className="pointer-events-none absolute inset-0 flex items-center overflow-hidden whitespace-pre text-[14px] text-fg"
          >
            {segments.map((s, i) => (
              <span key={i} className={cn(s.kind && "rounded-[3px]", s.kind && TOKEN_STYLE[s.kind])}>
                {s.text}
              </span>
            ))}
          </div>
          <input
            ref={input}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onScroll={syncScroll}
            onKeyUp={syncScroll}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void submit();
              }
              if (e.key === "Escape") {
                setText("");
                input.current?.blur();
              }
            }}
            spellCheck={false}
            placeholder={placeholder ?? "Add a task…  #tag  !high  @tomorrow_9:00  ^KEY  ~weekly  >agent"}
            aria-label="Quick add task"
            className="absolute inset-0 w-full bg-transparent text-[14px] text-transparent caret-fg outline-none placeholder:text-muted/70"
          />
        </div>
        {text ? (
          <button type="button" onClick={() => void submit()} className="flex items-center gap-1 rounded-ui-sm bg-accent px-2 py-1 text-[12px] font-medium text-accent-fg">
            Add <CornerDownLeft size={12} />
          </button>
        ) : (
          <Kbd combo="n" className="opacity-0 transition-opacity group-hover:opacity-100" />
        )}
      </div>
      {chips.length > 0 && (
        <div className="animate-in mt-1.5 flex flex-wrap items-center gap-1.5 pl-1 text-[11.5px]">
          {chips.map((c, i) => (
            <span key={i} className={cn("rounded-full px-2 py-0.5 font-medium", TOKEN_STYLE[c.kind])}>
              {c.label}
            </span>
          ))}
          {parsed?.title && <span className="truncate text-muted">→ “{parsed.title}”</span>}
        </div>
      )}
    </div>
  );
}
