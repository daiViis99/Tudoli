import { call } from "../api/client";
import type { VoiceConfig } from "../api/types";
// Browser-side audio: microphone capture and spoken replies. All AI calls happen in Rust.

const MIME_CANDIDATES = ["audio/webm;codecs=opus", "audio/webm", "audio/ogg;codecs=opus", "audio/mp4"];

export function pickMimeType(): string {
  if (typeof MediaRecorder === "undefined") return "";
  return MIME_CANDIDATES.find((m) => MediaRecorder.isTypeSupported(m)) ?? "";
}

export function voiceSupported(): boolean {
  return typeof navigator !== "undefined" && !!navigator.mediaDevices?.getUserMedia && typeof MediaRecorder !== "undefined";
}

export interface Recording {
  stop: () => Promise<{ base64: string; mime: string; ms: number }>;
  cancel: () => void;
}

export async function startRecording(): Promise<Recording> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
  const mime = pickMimeType();
  const recorder = new MediaRecorder(stream, mime ? { mimeType: mime } : undefined);
  const chunks: Blob[] = [];
  const startedAt = Date.now();
  recorder.ondataavailable = (e) => e.data.size && chunks.push(e.data);
  const release = () => stream.getTracks().forEach((t) => t.stop());
  recorder.start(250);
  return {
    stop: () =>
      new Promise((resolve, reject) => {
        recorder.onstop = async () => {
          release();
          try {
            const blob = new Blob(chunks, { type: recorder.mimeType || mime || "audio/webm" });
            resolve({ base64: await blobToBase64(blob), mime: blob.type, ms: Date.now() - startedAt });
          } catch (e) {
            reject(e);
          }
        };
        if (recorder.state === "inactive") recorder.onstop?.(new Event("stop"));
        else recorder.stop();
      }),
    cancel: () => {
      recorder.onstop = null;
      if (recorder.state !== "inactive") recorder.stop();
      release();
    },
  };
}

async function blobToBase64(blob: Blob): Promise<string> {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) binary += String.fromCharCode(...bytes.subarray(i, i + step));
  return btoa(binary);
}

export const OPENAI_VOICES = ["alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage", "shimmer"];

type SpeechConfig = Pick<VoiceConfig, "language" | "tts_engine" | "tts_voice" | "tts_rate" | "tts_volume">;

/** System voices the webview offers (they load asynchronously on some platforms). */
export function systemVoices(): Promise<SpeechSynthesisVoice[]> {
  if (typeof speechSynthesis === "undefined") return Promise.resolve([]);
  const now = speechSynthesis.getVoices();
  if (now.length) return Promise.resolve(now);
  return new Promise((resolve) => {
    const done = () => resolve(speechSynthesis.getVoices());
    speechSynthesis.addEventListener("voiceschanged", done, { once: true });
    setTimeout(done, 1500);
  });
}

const clampVolume = (v: number | undefined) => (typeof v === "number" && Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 1);

let player: HTMLAudioElement | null = null;
let speakToken = 0;

function speakSystem(text: string, cfg: SpeechConfig): void {
  if (typeof speechSynthesis === "undefined") return;
  speechSynthesis.cancel();
  const u = new SpeechSynthesisUtterance(text);
  const want = (cfg.language || navigator.language || "en").toLowerCase();
  u.lang = want;
  u.rate = Math.min(2, Math.max(0.5, cfg.tts_rate || 1));
  u.volume = clampVolume(cfg.tts_volume);
  const voices = speechSynthesis.getVoices();
  const voice = voices.find((v) => v.name === cfg.tts_voice) ?? voices.find((v) => v.lang.toLowerCase().startsWith(want.slice(0, 2)));
  if (voice) {
    u.voice = voice;
    u.lang = voice.lang;
  }
  speechSynthesis.speak(u);
}

/** Read text aloud with the configured engine. Falls back to the system voice if OpenAI fails. */
export async function speak(text: string, cfg: SpeechConfig): Promise<void> {
  if (!text) return;
  stopSpeaking();
  const token = ++speakToken;
  if (cfg.tts_engine === "openai") {
    try {
      const r = await call<{ audio_b64: string; mime: string }>("voice_speak", { text });
      if (token !== speakToken) return;
      player = new Audio(`data:${r.mime};base64,${r.audio_b64}`);
      player.volume = clampVolume(cfg.tts_volume);
      await player.play();
      return;
    } catch {
      if (token !== speakToken) return;
    }
  }
  speakSystem(text, cfg);
}

export function stopSpeaking(): void {
  speakToken++;
  if (player) {
    player.pause();
    player = null;
  }
  if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
}
