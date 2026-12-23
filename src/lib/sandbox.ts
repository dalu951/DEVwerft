// Schutz der Agenten. Spiegel der Rust-Typen aus crates/devwerft-core/src/sandbox.
import { invoke } from "@tauri-apps/api/core";
import type { MessageKey } from "#lib/i18n/index.svelte";

export type Level = "full" | "basic" | "limited";

export interface ExtraFolder {
  path: string;
  write: boolean;
}

export interface ProjectSandbox {
  enabled: boolean;
  folders: ExtraFolder[];
}

export interface SandboxStatus {
  level: Level;
  project: ProjectSandbox | null;
}

export const sandboxApi = {
  status: (project: string | null) => invoke<SandboxStatus>("sandbox_status", { project }),
  save: (project: string, settings: ProjectSandbox) =>
    invoke<ProjectSandbox>("sandbox_save", { project, settings }),
};

export interface Protection {
  label: MessageKey;
  text: MessageKey;
  tone: "ui-ok" | "ui-warn";
}

/** Was der Mensch über den Schutz wissen muss, ohne Fachbegriffe. */
export function protection(status: SandboxStatus): Protection {
  if (status.project && !status.project.enabled) {
    return { label: "sandbox.off", text: "sandbox.offText", tone: "ui-warn" };
  }
  switch (status.level) {
    case "full":
      return { label: "sandbox.on", text: "sandbox.onText", tone: "ui-ok" };
    case "basic":
      return { label: "sandbox.on", text: "sandbox.basicText", tone: "ui-ok" };
    case "limited":
      return { label: "sandbox.limited", text: "sandbox.limitedText", tone: "ui-warn" };
  }
}

/** Fügt einen Ordner hinzu; einen vorhandenen lässt die Liste, wie er ist. */
export function withFolder(settings: ProjectSandbox, path: string): ProjectSandbox {
  if (settings.folders.some((f) => f.path === path)) return settings;
  return { ...settings, folders: [...settings.folders, { path, write: false }] };
}
