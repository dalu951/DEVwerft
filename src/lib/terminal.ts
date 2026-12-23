import { Channel, invoke } from "@tauri-apps/api/core";
import { t } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/terminal und
// src-tauri/src/commands/terminal.rs (ADR-0020).

export type ScriptSource = "npm" | "cargo" | "make" | "just" | "task";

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

/** Ein Terminal aus der letzten Sitzung, das man wieder öffnen kann. */
export interface SavedTerminal {
  repo: string;
  title: string;
  script: string | null;
  command: string | null;
  dev_server: boolean;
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
  restorable: (repo: string) => invoke<SavedTerminal[]>("terminal_restorable", { repo }),
  forgetRestorable: (repo: string, index: number | null) =>
    invoke<void>("terminal_forget_restorable", { repo, index }),
};

export const sourceLabel: Record<ScriptSource, string> = {
  npm: "package.json",
  cargo: "Cargo",
  make: "Makefile",
  just: "Justfile",
  task: "Taskfile",
};

/** Gruppiert Aufgaben nach Herkunft, in fester Reihenfolge. */
export function groupScripts(scripts: Script[]): { source: ScriptSource; scripts: Script[] }[] {
  return (["npm", "cargo", "make", "just", "task"] as const)
    .map((source) => ({ source, scripts: scripts.filter((s) => s.source === source) }))
    .filter((g) => g.scripts.length > 0);
}

/** Farbschema für das eingebettete Terminal (hell oder dunkel). */
export function xtermTheme(mode: "light" | "dark") {
  if (mode === "dark") {
    return { background: "#09090b", foreground: "#e4e4e7", cursor: "#e4e4e7", selectionBackground: "#3f3f46" };
  }
  return { background: "#ffffff", foreground: "#18181b", cursor: "#18181b", selectionBackground: "#bfdbfe" };
}

/** Kurzer Zustand für Reiter und Aufgabenliste. */
export function statusText(info: TerminalInfo): string {
  if (info.running) return info.url ? t("terminal.status.runningPreview") : t("terminal.status.running");
  if (info.stopped) return t("terminal.status.stopped");
  if (info.exit_code === 0) return t("terminal.status.done");
  if (info.exit_code === null) return t("terminal.status.exited");
  return t("terminal.status.exitedCode", { code: info.exit_code });
}

/** Zuletzt gewählter Reiter je Projekt, überlebt den Ansichtswechsel. */
export const selectedTab: Record<string, number | undefined> = {};

export interface FileLinkMatch {
  text: string;
  path: string;
  line: number;
  column: number;
  start: number;
  end: number;
}

const FILE_LINK_RE = /(?<![:/\w])((?:\.{1,2}\/)?(?:[A-Za-z0-9_@.-]+\/)*[A-Za-z0-9_.-]+\.[A-Za-z0-9]{1,10}):(\d+)(?::(\d+))?/g;

/** Findet klickbare `datei:zeile[:spalte]`-Verweise in einer Terminalzeile. */
export function findFileLinks(line: string): FileLinkMatch[] {
  const out: FileLinkMatch[] = [];
  for (const match of line.matchAll(FILE_LINK_RE)) {
    const raw = match[0];
    const start = match.index ?? 0;
    const tokenStart = line.lastIndexOf(" ", start) + 1;
    const spaceAfter = line.indexOf(" ", start + raw.length);
    const token = line.slice(tokenStart, spaceAfter === -1 ? line.length : spaceAfter);
    if (/^[a-z][a-z0-9+.-]*:\/\//i.test(token)) continue;
    const path = match[1];
    if (/^\d+\.\d+$/.test(path)) continue;
    const lineNo = Number.parseInt(match[2], 10);
    const colNo = match[3] ? Number.parseInt(match[3], 10) : 1;
    if (!Number.isFinite(lineNo) || lineNo < 1) continue;
    out.push({
      text: raw,
      path,
      line: lineNo,
      column: Number.isFinite(colNo) && colNo > 0 ? colNo : 1,
      start,
      end: start + raw.length,
    });
  }
  return out;
}
