import { useEffect, useRef, useState } from "react";
import { Bot, Check, Loader2, Mic, RotateCcw, ShieldAlert, X } from "lucide-react";
import { Kbd, Button, IconButton } from "./ui";
import { useVoice } from "../store/voice";
import { cn } from "../lib/format";
import { useUi } from "../store/ui";

/** Mic button for the header; hidden while voice control is switched off. */
export function VoiceButton() {
  const enabled = useVoice((s) => s.config.enabled);
  const phase = useVoice((s) => s.phase);
  const toggle = useVoice((s) => s.toggle);
  if (!enabled) return null;
  return (
    <IconButton
      label={phase === "recording" ? "Stop and send" : "Talk to Tudoli"}
      active={phase !== "idle"}
      onClick={() => void toggle()}
      className={cn(phase === "recording" && "bg-danger/15 text-danger")}
    >
      {phase === "processing" ? <Loader2 size={15} className="animate-spin" /> : <Mic size={15} />}
    </IconButton>
  );
}

export function VoicePanel() {
  const { config, phase, panelOpen, transcript, reply, actions, pending, error, hasKey } = useVoice();
  const sendText = useVoice((s) => s.sendText);
  const confirm = useVoice((s) => s.confirm);
  const toggle = useVoice((s) => s.toggle);
  const closePanel = useVoice((s) => s.closePanel);
  const newConversation = useVoice((s) => s.newConversation);
  const openSettings = useUi((s) => s.openSettings);
  const [text, setText] = useState("");
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (panelOpen && phase === "idle") input.current?.focus();
  }, [panelOpen, phase]);

  if (!config.enabled || !panelOpen) return null;

  const status =
    phase === "recording"
      ? "Listening… release to send"
      : phase === "processing"
        ? "Thinking…"
        : phase === "confirming"
          ? "Please confirm"
          : null;

  return (
    <div role="dialog" aria-label="Voice control" className="animate-in fixed right-4 bottom-4 z-50 w-[min(420px,92vw)] rounded-ui-lg border border-border bg-surface shadow-2xl shadow-black/20">
      <div className="flex items-center gap-2 border-b border-border px-3 py-2">
        <button
          type="button"
          onClick={() => void toggle()}
          aria-label={phase === "recording" ? "Stop and send" : "Start listening"}
          className={cn("relative flex h-9 w-9 items-center justify-center rounded-full", phase === "recording" ? "bg-danger text-white" : "bg-accent/12 text-accent hover:bg-accent/20")}
        >
          {phase === "recording" && <span className="absolute inset-0 animate-ping rounded-full bg-danger/40" />}
          {phase === "processing" ? <Loader2 size={16} className="animate-spin" /> : <Mic size={16} className="relative" />}
        </button>
        <div className="min-w-0 flex-1">
          <div className="text-[13px] font-semibold">{status ?? "Voice control"}</div>
          {!status && (
            <div className="truncate text-[11.5px] text-muted">
              Hold <Kbd combo={config.ptt_key} /> and speak
            </div>
          )}
        </div>
        <IconButton label="New conversation" onClick={newConversation}>
          <RotateCcw size={14} />
        </IconButton>
        <IconButton label="Close voice panel" onClick={closePanel}>
          <X size={15} />
        </IconButton>
      </div>

      <div className="max-h-[50vh] space-y-2.5 overflow-y-auto px-4 py-3 text-[13px]">
        {transcript && (
          <div>
            <div className="text-[11px] uppercase tracking-wider text-muted">You</div>
            <div className="selectable">{transcript}</div>
          </div>
        )}
        {actions.length > 0 && (
          <ul className="space-y-0.5">
            {actions.map((a, i) => (
              <li key={i} className={cn("flex items-start gap-1.5 text-[12px]", a.ok ? "text-muted" : "text-danger")}>
                {a.ok ? <Check size={12} className="mt-0.5 shrink-0 text-success" /> : <X size={12} className="mt-0.5 shrink-0" />}
                <span className="selectable">{a.summary}</span>
              </li>
            ))}
          </ul>
        )}
        {pending && (
          <div className="rounded-ui border border-warning/50 bg-warning/10 p-3">
            <div className="flex items-center gap-2 font-medium">
              <ShieldAlert size={15} className="text-warning" />
              {pending.summary}?
            </div>
            <div className="mt-2 flex gap-2">
              <Button size="sm" variant="primary" onClick={() => void confirm(true)}>
                Yes, do it
              </Button>
              <Button size="sm" variant="outline" onClick={() => void confirm(false)}>
                Cancel
              </Button>
            </div>
          </div>
        )}
        {reply && (
          <div>
            <div className="flex items-center gap-1 text-[11px] uppercase tracking-wider text-muted">
              <Bot size={11} /> Tudoli
            </div>
            <div className="selectable">{reply}</div>
          </div>
        )}
        {error && (
          <div className="rounded-ui-sm bg-danger/10 px-3 py-2 text-[12.5px] text-danger">
            {error}
            {!hasKey && (
              <button type="button" className="ml-2 underline" onClick={() => openSettings("voice")}>
                Open settings
              </button>
            )}
          </div>
        )}
        {!transcript && !reply && !error && !status && (
          <p className="text-[12.5px] text-muted">
            Try: “add a task fix login bug for tomorrow, high priority”, “what is due today?”, “open the calendar”, “mark WEB-3 as done”, “run claude on WEB-5”.
          </p>
        )}
      </div>

      <form
        className="flex gap-2 border-t border-border p-2.5"
        onSubmit={(e) => {
          e.preventDefault();
          if (text.trim()) {
            void sendText(text);
            setText("");
          }
        }}
      >
        <input
          ref={input}
          value={text}
          onChange={(e) => setText(e.target.value)}
          disabled={phase === "processing" || phase === "recording"}
          placeholder="…or type a command"
          aria-label="Type a voice command"
          className="h-8 flex-1 rounded-ui-sm border border-border bg-bg px-2.5 text-[13px] outline-none focus:border-accent/60"
        />
        <Button type="submit" size="sm" variant="primary" disabled={!text.trim() || phase === "processing" || phase === "recording"}>
          Send
        </Button>
      </form>
    </div>
  );
}
