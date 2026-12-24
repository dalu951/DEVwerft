// Spiegel der Rust-Typen aus crates/devwerft-core/src/harness und ecc/setup.rs
import { invoke } from "#lib/tauri";
import { t } from "#lib/i18n/index.svelte";

export type HarnessKind = "claude" | "codex" | "kimi" | "opencode" | "gemini" | "antigravity" | "qwen";
export type Autonomy = "read-only" | "careful" | "autonomous";

/** Einordnung der installierten Version (ADR-0059). */
export type Compat = "checked" | "unchecked" | "outdated";

export interface HarnessInfo {
  kind: HarnessKind;
  label: string;
  target: string;
  installed: boolean;
  version: string | null;
  /** Ob DEVwerft mit dieser Version geprüft ist; null: nicht installiert. */
  compat: Compat | null;
  /** Freiheitsstufen, die der Agent im Hintergrund umsetzen kann. */
  autonomy: Autonomy[];
  /** Passende Modell-Adressen; leer: nur eigene Anmeldung. */
  model_apis: ("openai" | "anthropic")[];
  /** Einrichtung einmal für alle Projekte oder je Projekt. */
  setup_scope: "home" | "project";
  /** Rückfragen und Freigaben live beantwortbar (ADR-0026). */
  live_questions: boolean;
  /** Stellt auch eigene Fragen, statt nur um Freigaben zu bitten (ADR-0086). */
  asks_questions: boolean;
  /** Nimmt mitten in der Arbeit Nachrichten an (ADR-0070). */
  steerable: boolean;
}

/** Freiheitsstufen in der Oberfläche, von eng nach weit. */
export const AUTONOMY_LEVELS: { value: Autonomy; readonly label: string }[] = (
  ["read-only", "careful", "autonomous"] as const
).map((value) => ({
  value,
  get label() {
    return t(`autonomy.${value}`);
  },
}));

/** Die engste Stufe, die der Agent kann, ausgehend von `wanted`. */
export function fitAutonomy(info: HarnessInfo | undefined, wanted: Autonomy): Autonomy {
  if (!info || info.autonomy.includes(wanted)) return wanted;
  return info.autonomy[0] ?? wanted;
}

/** Kurzer Hinweis, wenn der installierte Agent „Nur lesen“ nicht kann (ADR-0082). */
export function autonomyHint(info: HarnessInfo | undefined): string | null {
  if (!info || info.autonomy.length === AUTONOMY_LEVELS.length) return null;
  return t("autonomy.noReadOnly", { name: info.label });
}

/** Was „Rückfragen an mich“ bei diesem Agenten bringt. */
export function askHint(info: HarnessInfo): string {
  const hint = t("req.askMeHint");
  return info.asks_questions ? hint : `${hint} ${t("req.onlyApprovals", { name: info.label })}`;
}

/** Ob „Selbstständig“ in einem Projekt auch Befehle umfasst (ADR-0067). */
export type CommandAccess = "open" | "needs-protection" | "protection-off";

export const commandAccess = (harness: HarnessKind, project: string) =>
  invoke<CommandAccess>("session_command_access", { harness, project });

/** Sagt vor dem Start, dass der Agent hier keine Befehle ausführt, und warum. */
export function commandNote(access: CommandAccess, asks: boolean): string | null {
  if (access === "open") return null;
  return `${t(`autonomy.${access}`)} ${t(asks ? "autonomy.commandsAsk" : "autonomy.commandsSkipped")}`;
}

/** Version und Prüfstand, zum Beispiel „2.1.357 · geprüft“. */
export function versionLabel(info: HarnessInfo): string {
  if (!info.installed) return t("setup.notInstalled");
  const version = info.version ?? t("setup.installed");
  if (!info.compat) return version;
  return `${version} · ${t(info.compat === "checked" ? "setup.compat.checked" : "setup.compat.unchecked")}`;
}

/** Was eine ungeprüfte Version bedeutet, sonst null. */
export function compatHint(info: HarnessInfo): string | null {
  if (!info.compat || info.compat === "checked") return null;
  return t(info.compat === "outdated" ? "setup.compat.outdatedHint" : "setup.compat.uncheckedHint", {
    name: info.label,
  });
}

/** Befehl für die Anmeldung bei Antigravity CLI. Unter Linux liegt sie sonst im
 * Schlüsselbund, unter Windows in dessen Gegenstück, und daran kommt ein
 * abgeschotteter Agent nicht (ADR-0093, ADR-0090). */
export function antigravityLogin(platform = globalThis.navigator?.platform ?? ""): string {
  const command = "agy login";
  if (platform.startsWith("Win")) return `$env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE='true'; ${command}`;
  return platform.startsWith("Linux") ? `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true ${command}` : command;
}

/** Aufzählung der Agenten für Hinweise (in der aktuellen Sprache). */
export const agentNames = () => t("agents.names");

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
  { kind: "allow" } | { kind: "deny"; message?: string | null } | { kind: "choose"; answers: Record<string, string> };

/** Wie Werkzeuge in Freigaben heißen, ohne Fachbegriffe. */
export function approvalTitle(tool: string): string {
  switch (tool) {
    case "Bash":
      return t("req.bash");
    case "Edit":
    case "MultiEdit":
    case "NotebookEdit":
      return t("req.edit");
    case "Write":
      return t("req.write");
    case "WebFetch":
      return t("req.fetch");
    case "WebSearch":
      return t("req.search");
    case "ExitPlanMode":
      return t("req.plan");
    default:
      return t("req.other", { tool: toolLabel(tool) });
  }
}

/** Ein Zeitraum, für den der Anbieter ein Kontingent zählt (ADR-0086). */
export interface QuotaWindow {
  /** Rest in Prozent. */
  left: number;
  minutes: number | null;
  /** Ab wann wieder alles frei ist, in Unix-Sekunden. */
  until: number | null;
}

export type SessionEvent =
  | { kind: "started"; session_id: string; model: string | null }
  | { kind: "text"; text: string }
  | { kind: "tool"; name: string; detail: string }
  | { kind: "tool-failed" }
  | { kind: "notice"; message: string }
  /** Der Anbieter nimmt gerade nichts an. Kommt direkt vor dem Ende (ADR-0079). */
  | { kind: "limit"; until: number | null }
  | { kind: "quota"; windows: QuotaWindow[] }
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

type ToolVerb = "edit" | "write" | "read" | "run" | "search" | "list" | "fetch" | "web" | "plan" | "delegate" | "skill";

const toolVerbs: Record<string, ToolVerb> = {
  edit: "edit",
  multiedit: "edit",
  write: "write",
  write_file: "write",
  replace: "edit",
  read: "read",
  read_file: "read",
  read_many_files: "read",
  bash: "run",
  run_shell_command: "run",
  grep: "search",
  glob: "search",
  search_file_content: "search",
  list_directory: "list",
  ls: "list",
  webfetch: "fetch",
  web_fetch: "fetch",
  websearch: "web",
  web_search: "web",
  todowrite: "plan",
  todo_write: "plan",
  task: "delegate",
  agent: "delegate",
  skill: "skill",
  // Kimi Code
  shell: "run",
  readfile: "read",
  writefile: "write",
  strreplacefile: "edit",
  searchweb: "web",
  fetchurl: "fetch",
  settodolist: "plan",
  // OpenCode
  list: "list",
  patch: "edit",
  // Gemini CLI
  google_web_search: "web",
  write_todos: "plan",
  // Antigravity CLI
  edit_file: "edit",
  run_command: "run",
  search_web: "web",
  update_steps: "plan",
  invoke_subagent: "delegate",
};

/** Menschliche Beschreibung eines Arbeitsschritts. */
export function toolLabel(name: string): string {
  const verb = toolVerbs[name.toLowerCase()];
  return verb ? t(`tool.${verb}`) : name;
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
