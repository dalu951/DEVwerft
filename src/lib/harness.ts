// Spiegel der Rust-Typen aus crates/devwerft-core/src/harness und ecc/setup.rs
export type HarnessKind = "claude" | "qwen";
export type Autonomy = "careful" | "autonomous";

export interface HarnessInfo {
  kind: HarnessKind;
  label: string;
  target: string;
  installed: boolean;
  version: string | null;
}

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
  | { kind: "finished"; success: boolean; summary: string; session_id: string | null; cost_usd: number | null };

export type SetupStep = { step: "install-package" } | { step: "install-target" } | { step: "repair" };

export type Readiness =
  | { state: "ready" }
  | { state: "needs-setup"; steps: SetupStep[] }
  | { state: "blocked"; reason: string };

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
  }
}

export const HOOKS_KEY = "devwerft.hooks";
export function hooksConsent(): boolean {
  return globalThis.localStorage?.getItem(HOOKS_KEY) === "true";
}
