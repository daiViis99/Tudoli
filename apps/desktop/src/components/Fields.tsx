import { useEffect, useRef, useState, type ReactNode } from "react";
import { CalendarClock, X } from "lucide-react";
import { call } from "../api/client";
import { cn, formatWhen } from "../lib/format";
import { MenuItem, Popover, usePopover } from "./ui";

/** Natural-language date input: type "fri 14:00", "+3d", "next week"; presets in a popover. */
export function DateField({
  value,
  allDay,
  onChange,
  placeholder = "Set date",
  presets = true,
}: {
  value: string | null;
  allDay?: boolean;
  onChange: (v: string | null) => void;
  placeholder?: string;
  presets?: boolean;
}) {
  const pop = usePopover();
  const [text, setText] = useState("");
  const [preview, setPreview] = useState<string | null>(null);
  const [invalid, setInvalid] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!text.trim()) {
      setPreview(null);
      setInvalid(false);
      return;
    }
    const id = window.setTimeout(() => {
      call<{ at: string; all_day: boolean }>("parse_date", { text })
        .then((d) => {
          setPreview(formatWhen(d.at, d.all_day));
          setInvalid(false);
        })
        .catch(() => {
          setPreview(null);
          setInvalid(true);
        });
    }, 120);
    return () => window.clearTimeout(id);
  }, [text]);

  const commit = (v: string | null) => {
    onChange(v);
    setText("");
    pop.close();
  };

  return (
    <>
      <button
        type="button"
        onClick={(e) => {
          pop.toggle(e.currentTarget);
          window.setTimeout(() => input.current?.focus(), 30);
        }}
        className={cn("flex h-7 min-w-0 items-center gap-1.5 rounded-ui-sm px-2 text-left text-[13px] hover:bg-surface-2", !value && "text-muted")}
      >
        <CalendarClock size={13} className="shrink-0 text-muted" />
        <span className="truncate">{value ? formatWhen(value, !!allDay) : placeholder}</span>
      </button>
      <Popover anchor={pop.anchor} open={pop.open} onClose={pop.close} width={250}>
        <div className="p-1">
          <input
            ref={input}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && text.trim() && !invalid) commit(text.trim());
            }}
            placeholder="tomorrow 9:00, fri, +3d…"
            className={cn("h-8 w-full rounded-ui-sm border bg-surface px-2 text-[13px] outline-none", invalid ? "border-danger/60" : "border-border focus:border-accent/60")}
          />
          <div className="h-5 px-1 pt-1 text-[11.5px]">
            {preview && <span className="text-success">→ {preview}</span>}
            {invalid && <span className="text-danger">Not a date I understand</span>}
          </div>
        </div>
        {presets && (
          <>
            <MenuItem onClick={() => commit("today")} hint="today">Today</MenuItem>
            <MenuItem onClick={() => commit("tomorrow")} hint="tmr">Tomorrow</MenuItem>
            <MenuItem onClick={() => commit("next week")} hint="mon">Next week</MenuItem>
            <MenuItem onClick={() => commit("+1m")} hint="+1m">In a month</MenuItem>
          </>
        )}
        {value && (
          <MenuItem danger icon={<X size={13} />} onClick={() => commit(null)}>
            Clear
          </MenuItem>
        )}
      </Popover>
    </>
  );
}

export function PropRow({ label, icon, children }: { label: string; icon?: ReactNode; children: ReactNode }) {
  return (
    <div className="grid min-h-8 grid-cols-[110px_1fr] items-center gap-2">
      <div className="flex items-center gap-1.5 text-[12.5px] text-muted">
        {icon}
        {label}
      </div>
      <div className="flex min-w-0 items-center">{children}</div>
    </div>
  );
}

/** Inline-editable text that commits on blur / Enter. */
export function InlineText({
  value,
  onCommit,
  placeholder,
  className,
  type = "text",
}: {
  value: string;
  onCommit: (v: string) => void;
  placeholder?: string;
  className?: string;
  type?: string;
}) {
  const [v, setV] = useState(value);
  useEffect(() => setV(value), [value]);
  return (
    <input
      type={type}
      value={v}
      placeholder={placeholder}
      onChange={(e) => setV(e.target.value)}
      onBlur={() => v !== value && onCommit(v)}
      onKeyDown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          setV(value);
          (e.target as HTMLInputElement).blur();
        }
      }}
      className={cn("h-7 w-full min-w-0 rounded-ui-sm border border-transparent bg-transparent px-2 text-[13px] outline-none hover:bg-surface-2 focus:border-accent/50 focus:bg-surface", className)}
    />
  );
}
