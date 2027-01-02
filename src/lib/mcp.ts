import { invoke } from "#lib/tauri";
import type { HarnessKind } from "#lib/harness";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/mcp
export type Transport =
  | { kind: "stdio"; command: string; args: string[]; env: Record<string, string> }
  | { kind: "http"; url: string; headers: Record<string, string> };

export interface McpServer {
  name: string;
  transport: Transport;
}

export type McpScope = "user" | "project";

export interface Placement {
  harness: HarnessKind;
  scope: McpScope;
}

export interface ServerOverview {
  name: string;
  summary: string;
  server: McpServer;
  placements: Placement[];
  secret_vars: string[];
}

export interface CatalogField {
  id: string;
  label: string;
  secret: boolean;
}

export interface CatalogEntry {
  id: string;
  description: string;
  /** Von DEVwerft mitgebracht (z. B. Ludmanager), steht vorn. */
  builtin: boolean;
  server: McpServer;
  fields: CatalogField[];
}

export interface McpOverview {
  servers: ServerOverview[];
  catalog: CatalogEntry[];
}

/** Agenten, deren MCP-Server DEVwerft verwaltet (wie `mcp::SUPPORTED`). */
export const mcpHarnesses: HarnessKind[] = ["claude", "codex", "gemini", "antigravity", "qwen", "opencode", "kimi"];

/** Zerlegt eine Befehlszeile in Programm und Argumente (Anführungszeichen erlaubt). */
export function splitCommand(line: string): string[] {
  const parts: string[] = [];
  const pattern = /"([^"]*)"|'([^']*)'|(\S+)/g;
  for (const match of line.matchAll(pattern)) parts.push(match[1] ?? match[2] ?? match[3]);
  return parts;
}

/** Namen, die alle Agenten annehmen. */
export function validName(name: string): boolean {
  return /^[A-Za-z0-9_][A-Za-z0-9_-]{0,63}$/.test(name);
}

/** Sieht ein Variablenname nach einem Geheimnis aus? */
export function looksSecret(key: string): boolean {
  return /TOKEN|KEY|SECRET|PAT|PASSWORD|AUTH/i.test(key);
}

export const mcp = {
  overview: (project: string | null) => invoke<McpOverview>("mcp_overview", { project }),
  addCatalog: (
    id: string,
    name: string,
    values: Record<string, string>,
    targets: HarnessKind[],
    scope: McpScope,
    project: string | null,
  ) => invoke<void>("mcp_add_catalog", { id, name, values, targets, scope, project }),
  addCustom: (
    server: McpServer,
    secretEnv: Record<string, string>,
    token: string | null,
    targets: HarnessKind[],
    scope: McpScope,
    project: string | null,
  ) => invoke<void>("mcp_add_custom", { server, secretEnv, token, targets, scope, project }),
  remove: (name: string, placements: Placement[], project: string | null) =>
    invoke<void>("mcp_remove", { name, placements, project }),
};
