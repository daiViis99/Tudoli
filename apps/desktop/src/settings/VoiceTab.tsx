import { useEffect, useState } from "react";
import { CheckCircle2, KeyRound, Loader2, Trash2 } from "lucide-react";
import { call, isTauri } from "../api/client";
import { Button, Input, Section, Switch } from "../components/ui";
import { errorMessage } from "../lib/format";
import { OPENAI_VOICES, speak, systemVoices } from "../voice/engine";
import { saveVoiceConfig, useVoice } from "../store/voice";
import { toast } from "../store/toast";
import { Kbd } from "../components/ui";

export function VoiceTab() {
  const cfg = useVoice((s) => s.config);
  const hasKey = useVoice((s) => s.hasKey);
  const refreshKey = useVoice((s) => s.refreshKey);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState<"save" | "test" | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [voices, setVoices] = useState<SpeechSynthesisVoice[]>([]);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => void refreshKey(), [refreshKey]);
  useEffect(() => void systemVoices().then(setVoices), []);

  const saveKey = async () => {
    setBusy("save");
    try {
      // Check before storing so a typo never ends up in the keychain.
      const t = await call<{ models: string[] }>("voice_test", { key });
      await call("voice_key_set", { key });
      setKey("");
      setModels(t.models);
      setStatus({ ok: true, text: `Key works and is stored in the ${isTauri ? "system keychain" : "dev bridge memory"} (${t.models.length} models available).${modelWarning(t.models)}` });
      await refreshKey();
    } catch (e) {
      setStatus({ ok: false, text: errorMessage(e) });
    } finally {
      setBusy(null);
    }
  };

  const test = async () => {
    setBusy("test");
    try {
      const t = await call<{ models: string[] }>("voice_test", {});
      setModels(t.models);
      setStatus({ ok: true, text: `Connection OK — ${t.models.length} models available.${modelWarning(t.models)}` });
    } catch (e) {
      setStatus({ ok: false, text: errorMessage(e) });
    } finally {
      setBusy(null);
    }
  };

  const removeKey = async () => {
    await call("voice_key_delete", {});
    setStatus(null);
    await refreshKey();
    toast("API key removed", "success");
  };

  const modelWarning = (list: string[]) => {
    const missing = [cfg.chat_model, cfg.transcribe_model].filter((m) => m && !list.includes(m));
    return missing.length ? ` Note: ${missing.join(" and ")} ${missing.length > 1 ? "are" : "is"} not available for this key — pick one from the suggestions below.` : "";
  };

  const speechModels = models.filter((m) => /whisper|transcribe/i.test(m));
  const chatModels = models.filter((m) => /gpt|^o\d|chat/i.test(m) && !/whisper|transcribe|tts|audio|realtime|image|embed|moderation/i.test(m));

  return (
    <div className="space-y-8">
      <Section title="Voice control">
        <div className="flex items-start justify-between gap-6">
          <p className="max-w-xl text-[12.5px] text-muted">
            Talk to Tudoli: add and change tasks, plan, schedule, review agents’ work, run agents and navigate — all by voice. Hold the push-to-talk key, speak, release.
            Your audio and commands are sent to the AI service you configure below (OpenAI by default) using <b>your own</b> API key. Switch it off at any time.
          </p>
          <Switch checked={cfg.enabled} onChange={(enabled) => void saveVoiceConfig({ enabled })} label="Enable voice control" />
        </div>
        {!isTauri && <p className="text-[12px] text-warning">Browser dev mode: the key is kept in memory by the dev bridge and disappears when it restarts.</p>}
      </Section>

      <Section title="OpenAI API key">
        {hasKey ? (
          <div className="flex items-center gap-3 rounded-ui border border-border p-3">
            <KeyRound size={16} className="text-success" />
            <div className="flex-1 text-[13px]">
              A key is stored in your {isTauri ? "system keychain" : "dev bridge memory"}.<span className="text-muted"> It is never shown again or written to the database.</span>
            </div>
            <Button size="sm" variant="outline" disabled={busy !== null} onClick={test} icon={busy === "test" ? <Loader2 size={13} className="animate-spin" /> : undefined}>
              Test
            </Button>
            <Button size="sm" variant="danger" icon={<Trash2 size={13} />} onClick={() => void removeKey()}>
              Remove
            </Button>
          </div>
        ) : (
          <div className="flex gap-2">
            <Input type="password" autoComplete="off" spellCheck={false} value={key} onChange={(e) => setKey(e.target.value)} placeholder="sk-…" aria-label="OpenAI API key" className="font-mono" />
            <Button variant="primary" disabled={!key.trim() || busy !== null} onClick={saveKey} icon={busy === "save" ? <Loader2 size={13} className="animate-spin" /> : undefined}>
              Test &amp; save
            </Button>
          </div>
        )}
        {status && (
          <div className={`flex items-start gap-1.5 text-[12.5px] ${status.ok ? "text-success" : "text-danger"}`}>
            {status.ok && <CheckCircle2 size={14} className="mt-0.5 shrink-0" />}
            <span>{status.text}</span>
          </div>
        )}
      </Section>

      <Section title="Models & service">
        <div className="grid grid-cols-[150px_1fr] items-center gap-x-4 gap-y-2.5 text-[13px]">
          <label htmlFor="v-chat">Assistant model</label>
          <Input id="v-chat" list="v-chat-models" value={cfg.chat_model} onChange={(e) => void saveVoiceConfig({ chat_model: e.target.value })} className="font-mono" />
          <label htmlFor="v-stt">Speech-to-text model</label>
          <Input id="v-stt" list="v-stt-models" value={cfg.transcribe_model} onChange={(e) => void saveVoiceConfig({ transcribe_model: e.target.value })} className="font-mono" />
          <label htmlFor="v-lang">Language hint</label>
          <Input id="v-lang" value={cfg.language} placeholder="auto-detect (or cs, en, de…)" onChange={(e) => void saveVoiceConfig({ language: e.target.value.trim() })} className="w-56" />
          <label htmlFor="v-url">API base URL</label>
          <Input id="v-url" value={cfg.base_url} onChange={(e) => void saveVoiceConfig({ base_url: e.target.value })} className="font-mono" />
        </div>
        <datalist id="v-chat-models">{chatModels.map((m) => <option key={m} value={m} />)}</datalist>
        <datalist id="v-stt-models">{speechModels.map((m) => <option key={m} value={m} />)}</datalist>
        <p className="text-[12px] text-muted">
          Run “Test” to load the models your key can use as suggestions. Any OpenAI-compatible service works (change the base URL); it must support chat completions with tool calling and audio transcriptions.
        </p>
      </Section>

      <Section title="Controls">
        <div className="grid grid-cols-[150px_1fr] items-center gap-x-4 gap-y-2.5 text-[13px]">
          <label htmlFor="v-ptt">Push-to-talk (in app)</label>
          <div className="flex items-center gap-3">
            <Input id="v-ptt" value={cfg.ptt_key} onChange={(e) => void saveVoiceConfig({ ptt_key: e.target.value })} className="w-44 font-mono" />
            <Kbd combo={cfg.ptt_key} />
          </div>
          {isTauri && (
            <>
              <label htmlFor="v-global">Push-to-talk (any app)</label>
              <div>
                <Input id="v-global" value={cfg.global_shortcut} onChange={(e) => void saveVoiceConfig({ global_shortcut: e.target.value })} className="w-56 font-mono" />
                {/(ctrl|control|commandorcontrol)/i.test(cfg.global_shortcut) && /(alt|option)/i.test(cfg.global_shortcut) && (
                  <p className="mt-1 max-w-md text-[12px] text-warning">
                    Ctrl+Alt is how Windows reports AltGr: with a shortcut like this you may no longer be able to type characters such as @ or € in other apps. Prefer Ctrl+Shift+… or a function key.
                  </p>
                )}
              </div>
            </>
          )}
          <span>Speak replies</span>
          <Switch checked={cfg.speak_replies} onChange={(speak_replies) => void saveVoiceConfig({ speak_replies })} label="Speak replies" />
          <label htmlFor="v-engine">Reading voice engine</label>
          <select id="v-engine" value={cfg.tts_engine} onChange={(e) => void saveVoiceConfig({ tts_engine: e.target.value as "system" | "openai", tts_voice: "" })} className="h-8 w-72 rounded-ui-sm border border-border bg-surface px-2 text-[13px]">
            <option value="system">System voices (free, offline)</option>
            <option value="openai">OpenAI voices (natural, uses your key)</option>
          </select>
          <label htmlFor="v-voice">Voice</label>
          <select id="v-voice" value={cfg.tts_voice} onChange={(e) => void saveVoiceConfig({ tts_voice: e.target.value })} className="h-8 w-72 rounded-ui-sm border border-border bg-surface px-2 text-[13px]">
            <option value="">Default for the language</option>
            {cfg.tts_engine === "openai"
              ? OPENAI_VOICES.map((v) => <option key={v}>{v}</option>)
              : voices.map((v) => (
                  <option key={v.name} value={v.name}>
                    {v.name} ({v.lang})
                  </option>
                ))}
          </select>
          {cfg.tts_engine === "openai" && (
            <>
              <label htmlFor="v-tts-model">Speech model</label>
              <Input id="v-tts-model" value={cfg.tts_model} onChange={(e) => void saveVoiceConfig({ tts_model: e.target.value })} className="w-72 font-mono" />
            </>
          )}
          <label htmlFor="v-volume">Volume</label>
          <div className="flex items-center gap-3">
            <input id="v-volume" type="range" min={0} max={1} step={0.05} value={cfg.tts_volume} onChange={(e) => void saveVoiceConfig({ tts_volume: Number(e.target.value) })} className="w-44 accent-[var(--accent)]" />
            <span className="w-10 font-mono text-[12px] text-muted">{Math.round(cfg.tts_volume * 100)}%</span>
          </div>
          <label htmlFor="v-rate">Speed</label>
          <div className="flex items-center gap-3">
            <input id="v-rate" type="range" min={0.5} max={2} step={0.05} value={cfg.tts_rate} onChange={(e) => void saveVoiceConfig({ tts_rate: Number(e.target.value) })} className="w-44 accent-[var(--accent)]" />
            <span className="w-10 font-mono text-[12px] text-muted">{cfg.tts_rate.toFixed(2)}×</span>
            <Button size="sm" variant="outline" onClick={() => void speak("Hello! This is how I will read your replies.", cfg)}>
              Try voice
            </Button>
          </div>
        </div>
        {cfg.tts_engine === "system" && voices.length === 0 && <p className="text-[12px] text-muted">This system exposes no voices to the app; install a voice pack in your OS speech settings.</p>}
        <p className="text-[12px] text-muted">
          Voice acts with your own permissions, but deleting, cancelling runs, starting agents and approving agents’ work always asks for an on-screen confirmation first.
          Keys are written like <code className="font-mono">ctrl+space</code>; the global shortcut uses Tauri syntax like <code className="font-mono">CommandOrControl+Shift+F9</code>.
        </p>
      </Section>
    </div>
  );
}
