import { invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/design und
// src-tauri/src/commands/design.rs (ADR-0041).

export const TINTS = ["neutral", "cool", "warm", "brand"] as const;
export const FONTS = ["sans", "humanist", "geometric", "rounded", "serif", "mono"] as const;
export const TEXT_SIZES = ["small", "normal", "large"] as const;
export const DENSITIES = ["compact", "normal", "airy"] as const;
export const SHADOWS = ["none", "soft", "strong"] as const;
export const MOTIONS = ["none", "calm", "lively"] as const;
export const MODES = ["auto", "light", "dark"] as const;
export const WIDTHS = ["narrow", "normal", "wide"] as const;
export const RADII = [0, 6, 10, 16, 24] as const;

/** Farben zum Anklicken, dazu geht jede eigene. */
export const SWATCHES = ["#2563eb", "#7c3aed", "#c026d3", "#e11d48", "#ea580c", "#ca8a04", "#15803d", "#0f766e", "#334155"] as const;

export type FontKind = (typeof FONTS)[number];

export interface Overrides {
  all?: Record<string, string>;
  light?: Record<string, string>;
  dark?: Record<string, string>;
}

export interface DesignChoice {
  schema: number;
  style: string;
  primary: string;
  tint: (typeof TINTS)[number];
  font: FontKind;
  headingFont: FontKind;
  textSize: (typeof TEXT_SIZES)[number];
  radius: number;
  density: (typeof DENSITIES)[number];
  shadow: (typeof SHADOWS)[number];
  motion: (typeof MOTIONS)[number];
  mode: (typeof MODES)[number];
  width: (typeof WIDTHS)[number];
  highContrast: boolean;
  overrides?: Overrides;
}

export interface DesignStyle {
  id: string;
  choice: DesignChoice;
}

export interface ContrastProblem {
  text: string;
  background: string;
  dark: boolean;
  ratio: number;
  needed: number;
}

export interface DesignPreview {
  light: Record<string, string>;
  dark: Record<string, string>;
  problems: ContrastProblem[];
}

export interface DesignUsage {
  ui_files: number;
  linked: boolean;
  hardcoded: number;
  files: { path: string; count: number }[];
}

export interface DesignVersion {
  commit: string;
  time: number;
  choice: DesignChoice;
}

export interface DesignOverview {
  choice: DesignChoice | null;
  usage: DesignUsage;
  history: DesignVersion[];
}

export const designApi = {
  styles: () => invoke<DesignStyle[]>("design_styles"),
  preview: (choice: DesignChoice) => invoke<DesignPreview>("design_preview", { choice }),
  overview: (project: string) => invoke<DesignOverview>("design_overview", { project }),
  save: (project: string, choice: DesignChoice) =>
    invoke<{ commit: string | null }>("design_save", { project, choice }),
  migrateBrief: (project: string) => invoke<string>("design_migrate_brief", { project }),
  wishBrief: (wish: string) => invoke<string>("design_wish_brief", { wish }),
};

/** Werte als `style`-Attribut, damit eine Vorschau sie nur für sich nutzt. */
export function styleAttr(values: Record<string, string>): string {
  return Object.entries(values)
    .map(([name, value]) => `${name}: ${value}`)
    .join("; ");
}

/** Welcher Modus in der Vorschau zu sehen ist. */
export function shownDark(mode: DesignChoice["mode"], wanted: "light" | "dark"): boolean {
  return mode === "auto" ? wanted === "dark" : mode === "dark";
}

/** Die Stufe, die einer beliebigen Rundung am nächsten kommt. */
export function nearestRadius(radius: number): (typeof RADII)[number] {
  return RADII.reduce((best, step) => (Math.abs(step - radius) < Math.abs(best - radius) ? step : best));
}

/** Eigene Werte zählen, unabhängig davon, wo sie stehen. */
export function overrideCount(choice: DesignChoice): number {
  const o = choice.overrides ?? {};
  return [o.all, o.light, o.dark].reduce((n, map) => n + Object.keys(map ?? {}).length, 0);
}

/** Gleiche Wahl, egal in welcher Reihenfolge die Felder stehen. */
export function sameChoice(a: DesignChoice | null, b: DesignChoice | null): boolean {
  if (!a || !b) return a === b;
  const plain = (value: unknown): unknown =>
    value && typeof value === "object"
      ? Object.fromEntries(
          Object.entries(value)
            .filter(([, v]) => !(v && typeof v === "object" && Object.keys(v).length === 0))
            .sort(([x], [y]) => x.localeCompare(y))
            .map(([k, v]) => [k, plain(v)]),
        )
      : value;
  return JSON.stringify(plain(a)) === JSON.stringify(plain(b));
}

/**
 * Wechselt den Stil. Eigene Farben würden den neuen Stil verdecken und fallen
 * weg, alle übrigen eigenen Werte (z. B. eine Menübreite) bleiben.
 */
export function applyStyle(style: DesignStyle, current: DesignChoice | null): DesignChoice {
  const all = Object.fromEntries(
    Object.entries(current?.overrides?.all ?? {}).filter(([name]) => !KNOWN.test(name)),
  );
  return { ...style.choice, overrides: Object.keys(all).length ? { all } : undefined };
}

const KNOWN = /^(color|font|text|space|radius|shadow|duration)-|^(control-height|layout-width)$/;

/** Nimmt `2563EB`, `#2563eb` oder `#26e` an und gibt `#rrggbb` zurück. */
export function parseHex(text: string): string | null {
  const hex = text.trim().replace(/^#/, "").toLowerCase();
  if (/^[0-9a-f]{3}$/.test(hex)) return `#${[...hex].map((c) => c + c).join("")}`;
  return /^[0-9a-f]{6}$/.test(hex) ? `#${hex}` : null;
}
