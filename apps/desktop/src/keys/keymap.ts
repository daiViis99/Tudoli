// Key combo handling. Combos are strings like "mod+k", "shift+t", "?" or two-step
// sequences like "g i". `mod` is ⌘ on macOS and Ctrl elsewhere.

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

const KEY_ALIASES: Record<string, string> = {
  " ": "space",
  arrowup: "up",
  arrowdown: "down",
  arrowleft: "left",
  arrowright: "right",
  esc: "escape",
  del: "delete",
  return: "enter",
};

function normalizeKey(key: string): string {
  const k = key.toLowerCase();
  return KEY_ALIASES[k] ?? k;
}

/** Canonical form of a single chord, e.g. "Shift+Mod+K" → "mod+shift+k". */
export function normalizeChord(chord: string): string {
  const parts = chord
    .toLowerCase()
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  // "mod++" style (plus key)
  if (chord.endsWith("++")) parts.push("+");
  const mods = new Set<string>();
  let key = "";
  for (const p of parts) {
    if (["mod", "ctrl", "meta", "cmd", "alt", "option", "shift"].includes(p)) {
      mods.add(p === "cmd" ? "meta" : p === "option" ? "alt" : p);
    } else key = normalizeKey(p);
  }
  const order = ["mod", "ctrl", "meta", "alt", "shift"].filter((m) => mods.has(m));
  return [...order, key].join("+");
}

/** Like normalizeChord, but the platform's primary modifier (Ctrl, or ⌘ on macOS) always becomes `mod`. */
export function canonicalChord(chord: string): string {
  const parts = normalizeChord(chord).split("+");
  const primary = isMac ? "meta" : "ctrl";
  const mapped = parts.map((p, i) => (i < parts.length - 1 && p === primary ? "mod" : p));
  const mods = ["mod", "ctrl", "meta", "alt", "shift"].filter((m) => mapped.slice(0, -1).includes(m));
  return [...new Set(mods), mapped[mapped.length - 1]].join("+");
}

export function normalizeCombo(combo: string): string {
  return combo.trim().split(/\s+/).map(normalizeChord).join(" ");
}

/** Chord for a keyboard event, or null for bare modifier presses. */
export function chordFromEvent(e: KeyboardEvent): string | null {
  const key = normalizeKey(e.key);
  if (["shift", "control", "alt", "meta"].includes(key)) return null;
  const mods: string[] = [];
  const modKey = isMac ? e.metaKey : e.ctrlKey;
  if (modKey) mods.push("mod");
  if (isMac && e.ctrlKey) mods.push("ctrl");
  if (!isMac && e.metaKey) mods.push("meta");
  if (e.altKey) mods.push("alt");
  // Shift is implied for symbols like "?" or "!" — only keep it for letters, digits and named keys.
  const printableSymbol = key.length === 1 && !/[a-z0-9]/.test(key);
  if (e.shiftKey && !printableSymbol) mods.push("shift");
  return [...mods, key].join("+");
}

const SYMBOLS: Record<string, string> = isMac
  ? { mod: "⌘", ctrl: "⌃", meta: "⌘", alt: "⌥", shift: "⇧" }
  : { mod: "Ctrl", ctrl: "Ctrl", meta: "Win", alt: "Alt", shift: "Shift" };

const KEY_LABELS: Record<string, string> = {
  up: "↑",
  down: "↓",
  left: "←",
  right: "→",
  enter: "↵",
  escape: "Esc",
  backspace: "⌫",
  delete: "Del",
  space: "Space",
};

/** Display labels for a combo: "mod+shift+k" → ["⌘", "⇧", "K"], sequences joined with "then". */
export function comboLabel(combo: string): string[][] {
  return normalizeCombo(combo)
    .split(" ")
    .map((chord) =>
      chord.split("+").map((p) => SYMBOLS[p] ?? KEY_LABELS[p] ?? (p.length === 1 ? p.toUpperCase() : p[0].toUpperCase() + p.slice(1))),
    );
}

export function isTypingTarget(el: EventTarget | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  return el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName);
}

/** Bindings that would collide: same combo, or one is a prefix sequence of another. */
export function findConflicts(bindings: Record<string, string[]>): Map<string, string[]> {
  const byCombo = new Map<string, string[]>();
  for (const [action, combos] of Object.entries(bindings)) {
    for (const c of combos) {
      const n = normalizeCombo(c);
      byCombo.set(n, [...(byCombo.get(n) ?? []), action]);
    }
  }
  const conflicts = new Map<string, string[]>();
  for (const [combo, actions] of byCombo) {
    const prefixed = [...byCombo.keys()].filter((o) => o !== combo && o.startsWith(combo + " "));
    if (actions.length > 1 || prefixed.length) {
      conflicts.set(combo, [...actions, ...prefixed.flatMap((p) => byCombo.get(p) ?? [])]);
    }
  }
  return conflicts;
}
