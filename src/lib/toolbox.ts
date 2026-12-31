// Vom leeren Rechner zum angemeldeten Agenten (ADR-0104): Was fehlt noch?
import type { HarnessKind } from "#lib/harness";
import { formatNumber, t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/toolbox und commands/toolbox.rs
export type Tool = "git" | "node";
export type Phase = "download" | "unpack" | "agent" | "setup";

export interface Part {
  tool: Tool;
  condition: "ready" | "missing" | "old";
  version: string | null;
  /** Byte, 0: nichts zu laden. */
  download: number;
  /** Kein Paket für dieses System, nur die Seite des Herstellers hilft. */
  manual: boolean;
}

export interface Agent {
  kind: HarnessKind;
  label: string;
  installed: boolean;
  /** DEVwerft kann ihn installieren und anmelden. */
  guided: boolean;
  signed: "in" | "out" | "unknown";
  /** Taugt für „Mein Produkt“. */
  builds: boolean;
}

export interface Overview {
  parts: Part[];
  agents: Agent[];
}

export interface InstallStatus {
  agent: HarnessKind;
  running: boolean;
  phase: Phase | null;
  tool: Tool | null;
  done: number;
  total: number;
  error: string | null;
  stopped: boolean;
}

export interface LoginStatus {
  agent: HarnessKind;
  running: boolean;
  has_link: boolean;
  takes_code: boolean;
  done: boolean;
  error: string | null;
}

/** Ein Programm, das DEVwerft selbst installiert hat (ADR-0118). */
export interface Held {
  label: string;
  /** null: Es startet nicht mehr. */
  version: string | null;
  wanted: string;
  /** refused: Die neue Fassung lief hier nicht, die alte blieb. */
  freshness: "current" | "old" | "refused";
}

export interface Renewal {
  running: boolean;
  /** Sobald kein Agent mehr arbeitet, geht es von selbst weiter. */
  waiting: boolean;
  error: string | null;
}

/** Drei Wege, wenn noch kein Agent da ist. */
export type Way = "claude" | "codex" | "own";
export const WAYS: readonly Way[] = ["claude", "codex", "own"];

/** Diese Agenten kann DEVwerft installieren und anmelden. */
export const guided = (kind: HarnessKind) => (WAYS as readonly string[]).includes(kind);

/** Der Weg mit eigenem Modell braucht einen Agenten, der ohne Konto startet. */
export const agentFor = (way: Way): HarnessKind => (way === "own" ? "codex" : way);

export type Page = { page: "tool"; tool: Tool } | { page: "agent"; agent: HarnessKind } | { page: "login" };

export interface Standing {
  /** Git oder Node.js fehlt oder ist zu alt. */
  tools: Part[];
  /** Der Agent, um den es geht; null: Es gibt noch keinen. */
  agent: Agent | null;
  /** Er ist da, aber sicher nicht angemeldet. */
  login: boolean;
  ready: boolean;
}

/**
 * Was bis zum ersten Auftrag fehlt. `building`: Nur Agenten zählen, die für
 * „Mein Produkt“ taugen. `preferred` ist der ausgewählte. Ohne Auswahl zählt
 * zuerst, wer schon arbeiten kann. `only`: Es geht nur mit `preferred`.
 */
export function standing(overview: Overview, building = false, preferred: HarnessKind | null = null, only = false): Standing {
  const tools = overview.parts.filter((p) => p.condition !== "ready");
  const there = overview.agents.filter((a) => a.installed && (!building || a.builds) && (!only || a.kind === preferred));
  const agent = there.find((a) => a.kind === preferred) ?? there.find((a) => a.signed !== "out") ?? there[0] ?? null;
  const login = agent?.signed === "out";
  return { tools, agent, login, ready: tools.length === 0 && agent !== null && !login };
}

/** Größe der Downloads von Git und Node.js, z. B. „132 MB“. */
export function megabytes(bytes: number): string {
  return `${formatNumber(Math.max(1, Math.round(bytes / 1e6)))} MB`;
}

export const downloadSize = (parts: Part[]): number => parts.reduce((sum, p) => sum + p.download, 0);

/** Ob ein Versuch zu Ende ging. Nach dem Warten dauert er oft kürzer als der Abstand, in dem die Oberfläche nachfragt. */
export function settled(before: Renewal | null, now: Renewal | null): boolean {
  if (now?.running) return false;
  return !!before?.running || (!!before?.waiting && !now?.waiting);
}

/** Gibt es etwas zu erneuern? `again`: nur, was hier schon einmal nicht lief. */
export function renewable(items: Held[]): "renew" | "again" | null {
  if (items.some((i) => i.freshness === "old")) return "renew";
  return items.some((i) => i.freshness === "refused") ? "again" : null;
}

export function freshnessText({ freshness, version, wanted }: Held): string {
  if (freshness === "current") return t("ownTools.current");
  if (freshness === "refused") return t("ownTools.refused", { version: wanted });
  return version ? t("ownTools.old", { version: wanted }) : t("ownTools.broken", { version: wanted });
}

export const toolbox = {
  overview: () => invoke<Overview>("toolbox_overview"),
  install: (agent: HarnessKind, hooks: boolean) => invoke<void>("toolbox_install", { agent, hooks }),
  status: () => invoke<InstallStatus | null>("toolbox_status"),
  stop: () => invoke<void>("toolbox_stop"),
  login: (agent: HarnessKind, usage: boolean) => invoke<void>("toolbox_login", { agent, usage }),
  loginStatus: () => invoke<LoginStatus | null>("toolbox_login_status"),
  code: (code: string) => invoke<void>("toolbox_login_code", { code }),
  stopLogin: () => invoke<void>("toolbox_login_stop"),
  held: () => invoke<Held[]>("toolbox_held"),
  renewal: () => invoke<Renewal>("toolbox_renewal"),
  renew: () => invoke<void>("toolbox_renew"),
  open: (page: Page) => invoke<void>("toolbox_open", { page }),
};
