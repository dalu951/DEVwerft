import { invoke } from "#lib/tauri";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { HarnessKind } from "#lib/harness";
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
  /** Eigene Vorschläge nach grüner CI selbst zusammenführen (ADR-0124). */
  merge_updates: boolean;
  /** Eigene Vorschläge bei roter CI zerlegen und frisch halten (ADR-0156). */
  mend_updates: boolean;
  /** Eine neue Version als Vorschlag vorbereiten, sobald es sich lohnt (ADR-0160). */
  prepare_versions: boolean;
  /** Dieser Agent räumt einmal im Monat etwas Kleines auf (ADR-0161). */
  tidy: HarnessKind | null;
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

/** Warum ein Vorschlag liegen bleibt. */
export type Hold =
  | "fresh"
  | "no-ci"
  | "ci-running"
  | "ci-red"
  | "foreign"
  | "major"
  | "unclear"
  | "draft"
  | "conflict"
  | "behind"
  | "blocked"
  | "base-red"
  | "previous"
  | "searching"
  | "refused"
  | "unsupported";

export interface OwnProposal {
  number: number;
  title: string;
  url: string;
  size: { kind: "small" | "unclear" } | { kind: "major"; packages: string[] };
  hold: Hold | null;
  /** Läuft gerade die Suche nach dem Paket, an dem die CI scheitert? */
  search: { culprits: PackageStep[] } | null;
  /** CI-Läufe, die die Suche schon ausgelöst hat. */
  runs: number;
  /** Die Suche endete ohne Ergebnis. */
  stuck: boolean;
}

/** Ein Paket, das durch ein Update andere Versionen bekam. */
export interface PackageStep {
  ecosystem: string;
  name: string;
  from: string[];
  to: string[];
}

/** Ein zurückgelegtes Paket, weil die CI damit rot wurde. */
export interface Shelved {
  step: PackageStep;
  /** Namen der roten Prüfungen. */
  checks: string[];
  url: string;
  at: number;
}

/** Eine vorbereitete Version, die auf den Menschen wartet. */
export interface OwnVersion {
  number: number;
  url: string;
  tag: string;
  why: { kind: "security" } | { kind: "many"; count: number } | { kind: "waiting"; days: number };
  /** Ein Mensch hat am Zweig gearbeitet. */
  touched: boolean;
  /** Zusammengeführt, aber noch ohne Tag. */
  landed: boolean;
  /** Widerspricht dem Hauptzweig und wächst deshalb nicht weiter. */
  conflict: boolean;
}

export type Outcome = { kind: "watching" | "fine" | "unwatched" | "red" } | { kind: "taken-back"; url: string };

/** Ein selbst zusammengeführtes Update. */
export interface Merged {
  number: number;
  title: string;
  url: string;
  base: string;
  at: number;
  outcome: Outcome;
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
  pending: OwnProposal | null;
  merged: Merged[];
  shelved: Shelved[];
  version: OwnVersion | null;
  /** So viele CI-Läufe darf die Suche je Vorschlag auslösen. */
  most_runs: number;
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
  unshelve: (path: string, { ecosystem, name }: PackageStep) =>
    invoke<ProjectStatus>("autopilot_unshelve", { path, ecosystem, name }),
  onChanged: (handler: (path: string) => void): Promise<UnlistenFn> =>
    listen<string>("autopilot-changed", (e) => handler(e.payload)),
};
