// Spiegel der Rust-Typen aus crates/devwerft-core/src/harness und ecc/setup.rs
import { t } from "$lib/i18n/index.svelte";

export type HarnessKind = "claude" | "codex" | "kimi" | "opencode" | "gemini" | "qwen";
export type Autonomy = "read-only" | "careful" | "autonomous";

export interface HarnessInfo {
  kind: HarnessKind;
  label: string;
  target: string;
  installed: boolean;
  version: string | null;
  /** Freiheitsstufen, die der Agent im Hintergrund umsetzen kann. */
  autonomy: Autonomy[];
  /** Passende Modell-Adressen; leer: nur eigene Anmeldung. */
  model_apis: ("openai" | "anthropic")[];
  /** Einrichtung einmal für alle Projekte oder je Projekt. */
  setup_scope: "home" | "project";
  /** Rückfragen und Freigaben live beantwortbar (ADR-0026). */
  live_questions: boolean;
}

/** Freiheitsstufen in der Oberfläche, von eng nach weit. */
export const AUTONOMY_LEVELS: { value: Autonomy; label: string }[] = [
  { value: "read-only", label: "Nur lesen: schaut sich um, ändert nichts" },
  { value: "careful", label: "Vorsichtig: nur Dateien bearbeiten" },
  { value: "autonomous", label: "Selbstständig: auch Befehle ausführen" },
];

/** Die engste Stufe, die der Agent kann, ausgehend von `wanted`. */
export function fitAutonomy(info: HarnessInfo | undefined, wanted: Autonomy): Autonomy {
  if (!info || info.autonomy.includes(wanted)) return wanted;
  return info.autonomy[0] ?? wanted;
}

/** Kurzer Hinweis, wenn ein Agent nicht alle Stufen kann. */
export function autonomyHint(info: HarnessInfo | undefined): string | null {
  if (!info || info.autonomy.length === AUTONOMY_LEVELS.length) return null;
  return `${info.label} arbeitet im Hintergrund immer selbstständig.`;
}

export const AGENT_NAMES = "Claude Code, Codex, Kimi Code, OpenCode, Gemini CLI oder Qwen Code";

export interface SessionRequest {
  harness: HarnessKind;
  workdir: string;
  task: string;
  autonomy: Autonomy;
  resume: string | null;
  /** Rückfragen und Freigaben live beantworten (nur wenn `live_questions`). */
  ask: boolean;
}

export interface QuestionOption {
  label: string;
  description: string;
}

export interface Question {
  question: string;
  header: string;
  options: QuestionOption[];
  multiSelect: boolean;
}

/** Antwort auf eine Freigabe oder Frage (Spiegel von `harness::Answer`). */
export type Answer =
  | { kind: "allow" }
  | { kind: "deny"; message?: string | null }
  | { kind: "choose"; answers: Record<string, string> };

/** Wie Werkzeuge in Freigaben heißen, ohne Fachbegriffe. */
export function approvalTitle(tool: string): string {
  switch (tool) {
    case "Bash":
      return "Befehl ausführen?";
    case "Edit":
    case "MultiEdit":
    case "NotebookEdit":
      return "Datei ändern?";
    case "Write":
      return "Datei schreiben?";
    case "WebFetch":
      return "Webseite abrufen?";
    case "WebSearch":
      return "Im Web suchen?";
    case "ExitPlanMode":
      return "Plan umsetzen?";
    default:
      return `${toolLabel(tool)} erlauben?`;
  }
}

export type SessionEvent =
  | { kind: "started"; session_id: string; model: string | null }
  | { kind: "text"; text: string }
  | { kind: "tool"; name: string; detail: string }
  | { kind: "tool-failed" }
  | { kind: "notice"; message: string }
  | {
      kind: "finished";
      success: boolean;
      summary: string;
      session_id: string | null;
      cost_usd: number | null;
      tokens: { input: number; output: number } | null;
    }
  | { kind: "approval"; request_id: string; tool: string; detail: string; reason: string | null }
  | { kind: "question"; request_id: string; questions: Question[] }
  | { kind: "answered"; request_id: string; summary: string };

export type SetupStep = { step: "install-package" } | { step: "install-target" } | { step: "repair" };

export type Readiness =
  | { state: "ready" }
  | { state: "needs-setup"; steps: SetupStep[] }
  | { state: "blocked"; reason: string }
  | { state: "per-project" };

const toolVerbs: Record<string, string> = {
  edit: "Bearbeitet",
  multiedit: "Bearbeitet",
  write: "Schreibt",
  write_file: "Schreibt",
  replace: "Bearbeitet",
  read: "Liest",
  read_file: "Liest",
  read_many_files: "Liest",
  bash: "Führt aus",
  run_shell_command: "Führt aus",
  grep: "Sucht",
  glob: "Sucht",
  search_file_content: "Sucht",
  list_directory: "Schaut in",
  ls: "Schaut in",
  webfetch: "Ruft ab",
  web_fetch: "Ruft ab",
  websearch: "Sucht im Web",
  web_search: "Sucht im Web",
  todowrite: "Plant",
  todo_write: "Plant",
  task: "Delegiert",
  agent: "Delegiert",
  skill: "Nutzt Skill",
  // Kimi Code
  shell: "Führt aus",
  readfile: "Liest",
  writefile: "Schreibt",
  strreplacefile: "Bearbeitet",
  searchweb: "Sucht im Web",
  fetchurl: "Ruft ab",
  settodolist: "Plant",
  // OpenCode
  list: "Schaut in",
  patch: "Bearbeitet",
  // Gemini CLI
  google_web_search: "Sucht im Web",
  write_todos: "Plant",
};

/** Menschliche Beschreibung eines Arbeitsschritts. */
export function toolLabel(name: string): string {
  return toolVerbs[name.toLowerCase()] ?? name;
}

/** Hinweise zur Einrichtung ohne Fachbegriffe. */
export function readinessLabel(r: Readiness | null): string {
  if (!r) return t("readiness.checking");
  switch (r.state) {
    case "ready":
      return t("readiness.ready");
    case "needs-setup":
      return t("readiness.needsSetup");
    case "blocked":
      return t("readiness.blocked");
    case "per-project":
      return t("readiness.perProject");
  }
}

export const HOOKS_KEY = "devwerft.hooks";
export function hooksConsent(): boolean {
  return globalThis.localStorage?.getItem(HOOKS_KEY) === "true";
}
