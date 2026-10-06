export interface ThemeColors {
  bg: string;
  surface: string;
  surface2: string;
  border: string;
  text: string;
  muted: string;
  accent: string;
  accentText: string;
  danger: string;
  warning: string;
  success: string;
  info: string;
  agent: string;
}

export interface Theme {
  id: string;
  name: string;
  dark: boolean;
  colors: ThemeColors;
  builtin?: boolean;
}

export type Density = "compact" | "comfortable" | "spacious";
export type FontChoice = "inter" | "system" | "mono";

export interface Appearance {
  mode: "system" | "light" | "dark";
  lightTheme: string;
  darkTheme: string;
  accent: string | null;
  radius: number;
  font: FontChoice;
  fontSize: number;
  density: Density;
  customThemes: Theme[];
  showRefs: boolean;
  weekStartsOn: 0 | 1;
  dayStartHour: number;
}

export const DEFAULT_APPEARANCE: Appearance = {
  mode: "system",
  lightTheme: "tudoli-light",
  darkTheme: "tudoli-dark",
  accent: null,
  radius: 8,
  font: "inter",
  fontSize: 14,
  density: "comfortable",
  customThemes: [],
  showRefs: true,
  weekStartsOn: 1,
  dayStartHour: 8,
};

export const BUILTIN_THEMES: Theme[] = [
  {
    id: "tudoli-light",
    name: "Tudoli Light",
    dark: false,
    builtin: true,
    colors: {
      bg: "#fbfbfc",
      surface: "#ffffff",
      surface2: "#f3f3f6",
      border: "#e6e6eb",
      text: "#1c1c22",
      muted: "#71717d",
      accent: "#5b4ff5",
      accentText: "#ffffff",
      danger: "#e5484d",
      warning: "#d97706",
      success: "#16a34a",
      info: "#2f80ed",
      agent: "#8b5cf6",
    },
  },
  {
    id: "tudoli-dark",
    name: "Tudoli Dark",
    dark: true,
    builtin: true,
    colors: {
      bg: "#111114",
      surface: "#18181c",
      surface2: "#202026",
      border: "#2a2a31",
      text: "#ececf1",
      muted: "#8b8b97",
      accent: "#7c70ff",
      accentText: "#ffffff",
      danger: "#f2555a",
      warning: "#f5a524",
      success: "#3fbf6f",
      info: "#4c9aff",
      agent: "#a78bfa",
    },
  },
  {
    id: "nord",
    name: "Nord",
    dark: true,
    builtin: true,
    colors: {
      bg: "#2b303b",
      surface: "#2e3440",
      surface2: "#3b4252",
      border: "#434c5e",
      text: "#eceff4",
      muted: "#a3acbd",
      accent: "#88c0d0",
      accentText: "#2e3440",
      danger: "#bf616a",
      warning: "#ebcb8b",
      success: "#a3be8c",
      info: "#81a1c1",
      agent: "#b48ead",
    },
  },
  {
    id: "midnight",
    name: "Midnight",
    dark: true,
    builtin: true,
    colors: {
      bg: "#0b0d12",
      surface: "#10131a",
      surface2: "#171b24",
      border: "#222836",
      text: "#e6e9f0",
      muted: "#7d8597",
      accent: "#38bdf8",
      accentText: "#04121b",
      danger: "#fb7185",
      warning: "#fbbf24",
      success: "#34d399",
      info: "#60a5fa",
      agent: "#c084fc",
    },
  },
  {
    id: "solarized-light",
    name: "Solarized Light",
    dark: false,
    builtin: true,
    colors: {
      bg: "#fdf6e3",
      surface: "#fffbee",
      surface2: "#eee8d5",
      border: "#e2dbc4",
      text: "#073642",
      muted: "#657b83",
      accent: "#268bd2",
      accentText: "#fdf6e3",
      danger: "#dc322f",
      warning: "#b58900",
      success: "#859900",
      info: "#2aa198",
      agent: "#6c71c4",
    },
  },
  {
    id: "paper",
    name: "Paper",
    dark: false,
    builtin: true,
    colors: {
      bg: "#f7f5f0",
      surface: "#fffdf8",
      surface2: "#efebe2",
      border: "#e3ded2",
      text: "#2b2924",
      muted: "#7c766a",
      accent: "#c2410c",
      accentText: "#ffffff",
      danger: "#b91c1c",
      warning: "#a16207",
      success: "#4d7c0f",
      info: "#1d4ed8",
      agent: "#7e22ce",
    },
  },
  {
    id: "graphite",
    name: "Graphite",
    dark: true,
    builtin: true,
    colors: {
      bg: "#161616",
      surface: "#1c1c1c",
      surface2: "#252525",
      border: "#303030",
      text: "#e8e8e8",
      muted: "#8f8f8f",
      accent: "#e8e8e8",
      accentText: "#161616",
      danger: "#ff6b6b",
      warning: "#ffb454",
      success: "#7fd67f",
      info: "#78b6ff",
      agent: "#c9a6ff",
    },
  },
  {
    id: "high-contrast",
    name: "High Contrast",
    dark: true,
    builtin: true,
    colors: {
      bg: "#000000",
      surface: "#0a0a0a",
      surface2: "#1a1a1a",
      border: "#5c5c5c",
      text: "#ffffff",
      muted: "#c8c8c8",
      accent: "#ffd60a",
      accentText: "#000000",
      danger: "#ff4d4d",
      warning: "#ffb000",
      success: "#4dff88",
      info: "#4dc3ff",
      agent: "#d9a6ff",
    },
  },
];

export const COLOR_LABELS: Record<keyof ThemeColors, string> = {
  bg: "Background",
  surface: "Surface",
  surface2: "Surface (raised)",
  border: "Border",
  text: "Text",
  muted: "Muted text",
  accent: "Accent",
  accentText: "Text on accent",
  danger: "Danger",
  warning: "Warning",
  success: "Success",
  info: "Info",
  agent: "Agent",
};

export function allThemes(a: Appearance): Theme[] {
  return [...BUILTIN_THEMES, ...a.customThemes];
}

export function findTheme(a: Appearance, id: string): Theme {
  return allThemes(a).find((t) => t.id === id) ?? BUILTIN_THEMES[0];
}

export function systemPrefersDark(): boolean {
  return typeof window !== "undefined" && window.matchMedia?.("(prefers-color-scheme: dark)").matches;
}

export function activeTheme(a: Appearance, prefersDark = systemPrefersDark()): Theme {
  const dark = a.mode === "dark" || (a.mode === "system" && prefersDark);
  return findTheme(a, dark ? a.darkTheme : a.lightTheme);
}

const FONTS: Record<FontChoice, string> = {
  inter: '"Inter Variable", "Inter", ui-sans-serif, system-ui, sans-serif',
  system: 'ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif',
  mono: '"JetBrains Mono Variable", ui-monospace, "SF Mono", monospace',
};

const ROW: Record<Density, string> = { compact: "30px", comfortable: "36px", spacious: "44px" };

export function applyAppearance(a: Appearance, prefersDark = systemPrefersDark()) {
  const theme = activeTheme(a, prefersDark);
  const root = document.documentElement;
  const c = { ...theme.colors, ...(a.accent ? { accent: a.accent } : {}) };
  for (const [k, v] of Object.entries(c)) {
    root.style.setProperty(`--${k.replace(/[A-Z]/g, (m) => "-" + m.toLowerCase())}`, v);
  }
  root.style.setProperty("--radius", `${a.radius}px`);
  root.style.setProperty("--font-ui", FONTS[a.font]);
  root.style.setProperty("--font-size", `${a.fontSize}px`);
  root.style.setProperty("--row", ROW[a.density]);
  root.dataset.theme = theme.id;
  root.style.colorScheme = theme.dark ? "dark" : "light";
  root.classList.toggle("dark", theme.dark);
}

/** Validate an imported theme (JSON pasted by the user). */
export function parseTheme(json: string): Theme {
  const raw = JSON.parse(json) as Partial<Theme>;
  if (!raw || typeof raw !== "object" || !raw.name || !raw.colors) throw new Error("A theme needs a name and colors");
  const base = raw.dark ? BUILTIN_THEMES[1] : BUILTIN_THEMES[0];
  const colors = { ...base.colors };
  for (const k of Object.keys(colors) as (keyof ThemeColors)[]) {
    const v = (raw.colors as Partial<ThemeColors>)[k];
    if (typeof v === "string" && /^#[0-9a-f]{3,8}$/i.test(v)) colors[k] = v;
  }
  return {
    id: `custom-${Date.now().toString(36)}`,
    name: String(raw.name).slice(0, 40),
    dark: !!raw.dark,
    colors,
  };
}
