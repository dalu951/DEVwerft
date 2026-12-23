import { t } from "#lib/i18n/index.svelte";
import type { DesignChoice } from "#lib/design";
import { invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/project und src-tauri/src/commands/project.rs
export type ProjectKind = "app" | "game";
export type StarterTemplate = "blank" | "rust-cli" | "node-ts" | "python-pkg" | "go-app" | "web-static" | "web-data" | "web-login";
export type Tool = "git" | "python" | "bash" | "browser";

export interface StarterInfo {
  id: StarterTemplate;
  /** Bekommt beim Anlegen ein Design (ADR-0041). */
  has_ui: boolean;
  label: string;
  summary: string;
  stack: string;
  files: string[];
}

export interface Prerequisite {
  tool: Tool;
  label: string;
  purpose: string;
  found: boolean;
  detail: string | null;
}

export interface InstallCommand {
  program: string;
  args: string[];
  tools: Tool[];
}

export type InstallPlan =
  | { kind: "nothing" }
  | { kind: "automatic"; manager: string; commands: InstallCommand[] }
  | { kind: "manual"; hints: string[] };

export interface PrerequisiteReport {
  items: Prerequisite[];
  plan: InstallPlan;
}

export interface Template {
  name: string;
  version: string;
  source: string;
}

export interface CreatedProject {
  path: string;
  kind: ProjectKind;
  commit: string;
  template: Template | null;
}

export const project = {
  prerequisites: () => invoke<PrerequisiteReport>("project_prerequisites"),
  installPrerequisites: () => invoke<PrerequisiteReport>("project_install_prerequisites"),
  starters: () => invoke<StarterInfo[]>("project_starters"),
  create: (kind: ProjectKind, parent: string, name: string, starter: StarterTemplate = "blank", design: DesignChoice | null = null) =>
    invoke<CreatedProject>("project_create", { request: { kind, parent, name, starter, design } }),
  defaultParent: () => invoke<string | null>("project_default_parent"),
};

/** Gleiche Regeln wie `validate_name` im Rust-Kern, für sofortige Rückmeldung. */
export function nameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return null;
  if ([...trimmed].length > 100) return t("newProject.tooLong");
  // eslint-disable-next-line no-control-regex
  if (/[<>:"/\\|?*\u0000-\u001f]/.test(trimmed) || trimmed === "." || trimmed === ".." || trimmed.endsWith(".")) {
    return t("newProject.badChars");
  }
  return null;
}

/** Pfad für die Anzeige zusammensetzen, ohne doppelte Trenner. */
export function joinPath(parent: string, name: string): string {
  if (!parent) return name.trim();
  const sep = parent.includes("\\") && !parent.includes("/") ? "\\" : "/";
  return parent.replace(/[\\/]+$/, "") + sep + name.trim();
}
