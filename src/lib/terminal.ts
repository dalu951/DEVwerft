import { Channel, invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/terminal und
// src-tauri/src/commands/terminal.rs (ADR-0020).

export type ScriptSource = "npm" | "cargo" | "make";

export interface Script {
  id: string;
  source: ScriptSource;
  name: string;
  command: string;
  detail: string;
  program: string;
  args: string[];
  dev_server: boolean;
}

export interface TerminalInfo {
  id: number;
  title: string;
  script: string | null;
  command: string | null;
  dev_server: boolean;
  running: boolean;
  exit_code: number | null;
  stopped: boolean;
  url: string | null;
}

export type TerminalEvent =
  | { type: "output"; data: string }
  | { type: "url"; url: string }
  | { type: "exited"; code: number };

function channel(onEvent: (e: TerminalEvent) => void) {
  const ch = new Channel<TerminalEvent>();
  ch.onmessage = onEvent;
  return ch;
}

export const terminalApi = {
  scripts: (repo: string) => invoke<Script[]>("terminal_scripts", { repo }),
  list: (repo: string) => invoke<TerminalInfo[]>("terminal_list", { repo }),
  open: (repo: string, script: string | null, cols: number, rows: number, onEvent: (e: TerminalEvent) => void) =>
    invoke<TerminalInfo>("terminal_open", { repo, script, cols, rows, onEvent: channel(onEvent) }),
  attach: (id: number, onEvent: (e: TerminalEvent) => void) =>
    invoke<string>("terminal_attach", { id, onEvent: channel(onEvent) }),
  write: (id: number, data: string) => invoke<void>("terminal_write", { id, data }),
  resize: (id: number, cols: number, rows: number) => invoke<void>("terminal_resize", { id, cols, rows }),
  stop: (id: number) => invoke<void>("terminal_stop", { id }),
  close: (id: number) => invoke<void>("terminal_close", { id }),
  openInBrowser: (url: string) => invoke<void>("preview_open_browser", { url }),
};

export const sourceLabel: Record<ScriptSource, string> = {
  npm: "package.json",
  cargo: "Cargo",
  make: "Makefile",
};

/** Gruppiert Aufgaben nach Herkunft, in fester Reihenfolge. */
export function groupScripts(scripts: Script[]): { source: ScriptSource; scripts: Script[] }[] {
  return (["npm", "cargo", "make"] as const)
    .map((source) => ({ source, scripts: scripts.filter((s) => s.source === source) }))
    .filter((g) => g.scripts.length > 0);
}

/** Kurzer Zustand für Reiter und Aufgabenliste. */
export function statusText(t: TerminalInfo): string {
  if (t.running) return t.url ? "läuft · Vorschau bereit" : "läuft";
  if (t.stopped) return "angehalten";
  if (t.exit_code === 0) return "fertig";
  if (t.exit_code === null) return "beendet";
  return `beendet (Code ${t.exit_code})`;
}

/** Zuletzt gewählter Reiter je Projekt, überlebt den Ansichtswechsel. */
export const selectedTab: Record<string, number | undefined> = {};
