import { create } from "zustand";

export interface AccentPreset {
  id: string;
  name: string;
  hex: string;
}

export const ACCENT_PRESETS: AccentPreset[] = [
  { id: "mono", name: "Чистый монохром", hex: "#ffffff" },
  { id: "indigo", name: "Эфирный индиго", hex: "#6366f1" },
  { id: "cyan", name: "Ледяной циан", hex: "#06b6d4" },
  { id: "emerald", name: "Изумруд", hex: "#10b981" },
  { id: "ruby", name: "Неоновый рубин", hex: "#f43f5e" },
  { id: "amber", name: "Янтарь", hex: "#f59e0b" },
];

const STORAGE_KEY = "aether_android_accent_hex";

export function normalizeHex(raw: string): string | null {
  const cleaned = raw.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(cleaned)) {
    const expanded = cleaned
      .split("")
      .map((c) => c + c)
      .join("");
    return `#${expanded.toLowerCase()}`;
  }
  if (/^[0-9a-fA-F]{6}$/.test(cleaned)) {
    return `#${cleaned.toLowerCase()}`;
  }
  return null;
}

export function computeYiqContrast(hex: string): {
  r: number;
  g: number;
  b: number;
  yiq: number;
  foreground: "#09090b" | "#ffffff";
  glow: string;
} {
  const normalized = normalizeHex(hex) ?? "#ffffff";
  const r = parseInt(normalized.slice(1, 3), 16);
  const g = parseInt(normalized.slice(3, 5), 16);
  const b = parseInt(normalized.slice(5, 7), 16);
  const yiq = 0.299 * r + 0.587 * g + 0.114 * b;
  const isBright = yiq > 160;
  return {
    r,
    g,
    b,
    yiq,
    foreground: isBright ? "#09090b" : "#ffffff",
    glow: isBright
      ? `rgba(${r}, ${g}, ${b}, 0.10)`
      : `rgba(${r}, ${g}, ${b}, 0.24)`,
  };
}

export function applyThemeCssVars(hex: string): void {
  const normalized = normalizeHex(hex) ?? "#ffffff";
  const { r, g, b, foreground, glow } = computeYiqContrast(normalized);
  const root = document.documentElement.style;
  root.setProperty("--accent", normalized);
  root.setProperty("--accent-rgb", `${r}, ${g}, ${b}`);
  root.setProperty("--accent-foreground", foreground);
  root.setProperty("--accent-glow", glow);
}

interface ThemeState {
  accentHex: string;
  yiq: number;
  accentForeground: "#09090b" | "#ffffff";
  setAccentHex: (hex: string) => void;
  initTheme: () => void;
}

function loadInitialHex(): string {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    const valid = saved ? normalizeHex(saved) : null;
    return valid ?? "#ffffff";
  } catch {
    return "#ffffff";
  }
}

const initialHex = loadInitialHex();
const initialContrast = computeYiqContrast(initialHex);

export const useThemeStore = create<ThemeState>((set) => ({
  accentHex: initialHex,
  yiq: initialContrast.yiq,
  accentForeground: initialContrast.foreground,
  setAccentHex: (rawHex: string) => {
    const normalized = normalizeHex(rawHex);
    if (!normalized) return;
    const contrast = computeYiqContrast(normalized);
    applyThemeCssVars(normalized);
    try {
      localStorage.setItem(STORAGE_KEY, normalized);
    } catch {
      // Ignore storage quota errors
    }
    set({
      accentHex: normalized,
      yiq: contrast.yiq,
      accentForeground: contrast.foreground,
    });
  },
  initTheme: () => {
    const hex = loadInitialHex();
    const contrast = computeYiqContrast(hex);
    applyThemeCssVars(hex);
    set({
      accentHex: hex,
      yiq: contrast.yiq,
      accentForeground: contrast.foreground,
    });
  },
}));
