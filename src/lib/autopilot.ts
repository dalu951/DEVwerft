import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { i18n } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/care/autopilot und src-tauri/src/commands/autopilot.rs

export type Frequency = "daily" | "weekly";
export type Level = "info" | "warning" | "critical";

export interface Settings {
  enabled: boolean;
  frequency: Frequency;
  weekday: number;
  hour: number;
  dependencies: boolean;
  security: boolean;
  branches: boolean;
  triage: boolean;
  guide: boolean;
  propose_updates: boolean;
  notify: boolean;
}

export interface Finding {
  area: string;
  level: Level;
  key: string;
  text: string;
}

export interface Proposal {
  title: string;
  branch: string;
  url: string;
  existing: boolean;
}

export interface RunReport {
  started: number;
  finished: number;
  scheduled: boolean;
  findings: Finding[];
  proposal: Proposal | null;
}

export interface ProjectStatus {
  settings: Settings;
  history: RunReport[];
  next_run: number | null;
  running: boolean;
  paused: boolean;
}

export interface GlobalStatus {
  paused: boolean;
  background: boolean;
  autostart: boolean;
  enabled_projects: number;
}

/** Nächster Termin in der Sprache der Oberfläche, z. B. „Montag, 21.12., 09:00“. */
export function formatWhen(unix: number): string {
  return new Date(unix * 1000).toLocaleString(i18n.locale, {
    weekday: "long",
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export const autopilot = {
  status: (path: string) => invoke<ProjectStatus>("autopilot_status", { path }),
  save: (path: string, settings: Settings) => invoke<ProjectStatus>("autopilot_save", { path, settings }),
  global: () => invoke<GlobalStatus>("autopilot_global"),
  setGlobal: (g: Pick<GlobalStatus, "paused" | "background" | "autostart">) =>
    invoke<GlobalStatus>("autopilot_set_global", g),
  runNow: (path: string) => invoke<RunReport>("autopilot_run_now", { path }),
  onChanged: (handler: (path: string) => void): Promise<UnlistenFn> =>
    listen<string>("autopilot-changed", (e) => handler(e.payload)),
};
