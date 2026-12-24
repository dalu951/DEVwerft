// Schutz der Agenten. Spiegel der Rust-Typen aus crates/devwerft-core/src/sandbox.
import { invoke } from "@tauri-apps/api/core";
import type { MessageKey } from "#lib/i18n/index.svelte";

export type Level = "full" | "basic" | "limited";

export interface ExtraFolder {
  path: string;
  write: boolean;
}

/** Was Agenten im Internet erreichen dürfen (ADR-0090). */
export interface NetRules {
  limited: boolean;
  hosts: string[];
}

export interface ProjectSandbox {
  enabled: boolean;
  folders: ExtraFolder[];
  net: NetRules;
}

export interface SandboxStatus {
  level: Level;
  project: ProjectSandbox | null;
  /** Ob sich das Netz auf erlaubte Ziele beschränken lässt. */
  net: boolean;
  /** Zuletzt abgelehnte Ziele des Projekts. */
  blocked: string[];
  /** Der Schutz braucht auf diesem System eine Einrichtung (Windows). */
  setup: boolean;
}

export const sandboxApi = {
  status: (project: string | null) => invoke<SandboxStatus>("sandbox_status", { project }),
  save: (project: string, settings: ProjectSandbox) =>
    invoke<ProjectSandbox>("sandbox_save", { project, settings }),
  setup: (project: string | null, on: boolean) => invoke<SandboxStatus>("sandbox_setup", { project, on }),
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
      return {
        label: "sandbox.limited",
        text: status.setup ? "sandbox.setupText" : "sandbox.limitedText",
        tone: "ui-warn",
      };
  }
}

/** Fügt einen Ordner hinzu; einen vorhandenen lässt die Liste, wie er ist. */
export function withFolder(settings: ProjectSandbox, path: string): ProjectSandbox {
  if (settings.folders.some((f) => f.path === path)) return settings;
  return { ...settings, folders: [...settings.folders, { path, write: false }] };
}

/** Erlaubt ein weiteres Ziel. Ob es eines ist, prüft der Kern beim Speichern. */
export function withHost(settings: ProjectSandbox, host: string): ProjectSandbox {
  const name = host.trim();
  if (!name || settings.net.hosts.includes(name)) return settings;
  return { ...settings, net: { ...settings.net, hosts: [...settings.net.hosts, name] } };
}

export function withoutHost(settings: ProjectSandbox, host: string): ProjectSandbox {
  return { ...settings, net: { ...settings.net, hosts: settings.net.hosts.filter((h) => h !== host) } };
}
