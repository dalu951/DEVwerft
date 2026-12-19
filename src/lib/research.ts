// Spiegel der Rust-Typen aus crates/devwerft-core/src/research (ADR-0030)
import type { HarnessKind } from "$lib/harness";
import type { PhaseState } from "$lib/flow";

export type ResearchStep = "inventory" | "knowledge" | "explore" | "decide";
export type Route = "direct" | "roadmap";
export type SkillState = "unknown" | "installed" | "missing" | "added" | "not-available";

export interface ResearchRequest {
  harness: HarnessKind;
  workdir: string;
  goal: string;
}

export interface KnowledgeHit {
  title: string;
  snippet: string;
  score: number;
}

export interface ResearchReport {
  title: string;
  summary: string;
  relevant_files: string[];
  libraries: { name: string; ecosystem: string; reason: string; present: boolean }[];
  skills: { name: string; reason: string; state: SkillState }[];
  agents: { role: string; reason: string }[];
  subtasks: {
    title: string;
    description: string;
    acceptance: string[];
    depends_on: number[];
    estimate_hours: number;
  }[];
  risks: string[];
  questions: string[];
  scope: "small" | "large";
}

export type ResearchEvent =
  | { kind: "step"; step: ResearchStep; state: PhaseState; detail: string }
  | { kind: "activity"; tool: string; detail: string }
  | { kind: "knowledge"; source: string; hits: KnowledgeHit[] }
  | { kind: "report"; report: ResearchReport; route: Route; context: string }
  | { kind: "finished"; success: boolean; summary: string };

export interface Planned {
  phase: string;
  tasks: string[];
  created: boolean;
}

export type LudmanagerStatus =
  | { state: "locked" }
  | { state: "active"; tools: string[] }
  | { state: "invalid-key" }
  | { state: "no-subscription" }
  | { state: "unavailable"; reason: string };

export interface LudmanagerInfo {
  url: string;
  status: LudmanagerStatus;
  message: string;
}

export const RESEARCH_STEPS: { id: ResearchStep; title: string; hint: string }[] = [
  { id: "inventory", title: "Bestand aufnehmen", hint: "Sprachen, Bibliotheken, Doku und Skills" },
  { id: "knowledge", title: "Wissen abfragen", hint: "Notizen und Entscheidungen aus dem Ludmanager" },
  { id: "explore", title: "Code und Doku erkunden", hint: "Der Agent liest nur, er ändert nichts" },
  { id: "decide", title: "Entscheiden", hint: "Was nötig ist und wie gebaut wird" },
];

export interface ResearchStepView {
  state: PhaseState | "waiting";
  detail: string;
}

export type ResearchView = Record<ResearchStep, ResearchStepView>;

export function emptyResearch(): ResearchView {
  return Object.fromEntries(
    RESEARCH_STEPS.map((s) => [s.id, { state: "waiting", detail: "" }]),
  ) as unknown as ResearchView;
}

/** Fachleute in Alltagssprache statt interner Agentennamen. */
const ROLES: Record<string, string> = {
  "security-reviewer": "Sicherheitsprüfung",
  "database-reviewer": "Datenbank-Prüfung",
  "code-reviewer": "Code-Review",
  "e2e-runner": "Ende-zu-Ende-Tests",
  "tdd-guide": "Testbegleitung",
  "architect": "Architektur",
  "planner": "Planung",
  "build-error-resolver": "Build-Fehler beheben",
  "refactor-cleaner": "Aufräumen",
  "doc-updater": "Dokumentation",
  "performance-optimizer": "Performance",
};

export function roleLabel(role: string): string {
  const key = role.trim().toLowerCase();
  if (ROLES[key]) return ROLES[key];
  const pretty = key.replace(/[-_]+/g, " ").trim();
  return pretty ? pretty[0].toUpperCase() + pretty.slice(1) : role;
}

export function skillLabel(state: SkillState): string {
  switch (state) {
    case "installed":
      return "aktiv";
    case "added":
      return "nachinstalliert";
    case "missing":
      return "fehlt";
    case "not-available":
      return "nicht verfügbar";
    default:
      return "";
  }
}

export function ludmanagerBadge(info: LudmanagerInfo | null): { text: string; tone: string } {
  switch (info?.status.state) {
    case "active":
      return { text: "Verbunden", tone: "ui-ok" };
    case "invalid-key":
      return { text: "Schlüssel ungültig", tone: "ui-err" };
    case "no-subscription":
      return { text: "Abo fehlt", tone: "ui-warn" };
    case "unavailable":
      return { text: "Nicht erreichbar", tone: "ui-warn" };
    case "locked":
      return { text: "Nur mit Abo", tone: "ui-neutral" };
    default:
      return { text: "Prüft …", tone: "ui-neutral" };
  }
}

export function applyResearchEvent(view: ResearchView, event: ResearchEvent): void {
  if (event.kind !== "step") return;
  const s = view[event.step];
  s.state = event.state;
  if (event.detail || event.state !== "running") s.detail = event.detail;
}
