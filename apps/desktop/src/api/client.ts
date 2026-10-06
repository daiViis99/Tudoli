// Transport to tudoli-core: Tauri IPC inside the desktop app, or the `tudoli serve`
// HTTP bridge when the UI runs in a plain browser (`pnpm dev:web`).

import type { ApiError } from "./types";

export class TudoliError extends Error {
  code: string;
  constructor(err: ApiError) {
    super(err.message);
    this.code = err.code;
  }
}

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const bridgeUrl = (import.meta.env.VITE_BRIDGE_URL as string | undefined) ?? "http://127.0.0.1:7878";

function toError(e: unknown): TudoliError {
  if (e instanceof TudoliError) return e;
  if (e && typeof e === "object" && "message" in e) {
    const o = e as { code?: string; message: string };
    return new TudoliError({ code: o.code ?? "internal", message: o.message });
  }
  return new TudoliError({ code: "internal", message: String(e) });
}

export async function call<T = unknown>(method: string, params: object = {}): Promise<T> {
  if (isTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    try {
      return await invoke<T>("call", { method, params });
    } catch (e) {
      throw toError(e);
    }
  }
  let res: Response;
  try {
    res = await fetch(`${bridgeUrl}/call`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ method, params }),
    });
  } catch {
    throw new TudoliError({
      code: "bridge_unreachable",
      message: `Cannot reach the Tudoli bridge at ${bridgeUrl}. Start it with \`pnpm bridge\`.`,
    });
  }
  const body = (await res.json()) as { ok?: T; error?: ApiError };
  if (body.error) throw new TudoliError(body.error);
  return body.ok as T;
}

/** Invoke a Tauri-only command (returns null in the browser). */
export async function native<T>(command: string, args: Record<string, unknown> = {}): Promise<T | null> {
  if (!isTauri) return null;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

/**
 * Subscribe to database changes from any process (agents via CLI/MCP, other windows).
 * Returns an unsubscribe function.
 */
export function onDatabaseChange(cb: () => void): () => void {
  let disposed = false;
  if (isTauri) {
    let unlisten: (() => void) | undefined;
    import("@tauri-apps/api/event").then(({ listen }) =>
      listen("db-changed", () => cb()).then((u) => {
        if (disposed) u();
        else unlisten = u;
      }),
    );
    return () => {
      disposed = true;
      unlisten?.();
    };
  }
  let last = -1;
  const tick = async () => {
    try {
      const seq = await call<number>("last_seq");
      if (last !== -1 && seq !== last) cb();
      last = seq;
    } catch {
      /* bridge offline */
    }
  };
  tick();
  const id = window.setInterval(tick, 1200);
  return () => {
    disposed = true;
    window.clearInterval(id);
  };
}

/** Listen to a Tauri event (no-op in the browser). */
export function onNativeEvent<T>(name: string, cb: (payload: T) => void): () => void {
  if (!isTauri) return () => {};
  let unlisten: (() => void) | undefined;
  let disposed = false;
  import("@tauri-apps/api/event").then(({ listen }) =>
    listen<T>(name, (e) => cb(e.payload)).then((u) => {
      if (disposed) u();
      else unlisten = u;
    }),
  );
  return () => {
    disposed = true;
    unlisten?.();
  };
}
