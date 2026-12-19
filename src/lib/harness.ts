// Spiegel der Rust-Typen aus crates/devwerft-core/src/harness und ecc/setup.rs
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
    };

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
  if (!r) return "Prüfe …";
  switch (r.state) {
    case "ready":
      return "Bereit";
    case "needs-setup":
      return "Wird beim ersten Start eingerichtet";
    case "blocked":
      return "Braucht dich";
    case "per-project":
      return "Wird je Projekt eingerichtet";
  }
}

export const HOOKS_KEY = "devwerft.hooks";
export function hooksConsent(): boolean {
  return globalThis.localStorage?.getItem(HOOKS_KEY) === "true";
}
