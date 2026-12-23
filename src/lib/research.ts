// Spiegel der Rust-Typen aus crates/devwerft-core/src/research (ADR-0030)
import type { Selection } from "#lib/attachments.svelte";
import type { HarnessKind } from "#lib/harness";
import type { LinkedIssue, PhaseState } from "#lib/flow";
import type { Hidden } from "#lib/foreign";
import { t, type MessageKey } from "#lib/i18n/index.svelte";

export type ResearchStep = "inventory" | "knowledge" | "explore" | "decide";
export type Route = "direct" | "roadmap";
export type SkillState = "unknown" | "installed" | "missing" | "added" | "not-available";

export interface ResearchRequest {
  harness: HarnessKind;
  workdir: string;
  goal: string;
  issue: LinkedIssue | null;
  attachments?: Selection | null;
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
  | { kind: "hidden"; items: Hidden[] }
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

export const RESEARCH_STEPS: ResearchStep[] = ["inventory", "knowledge", "explore", "decide"];

export function stepTitle(step: ResearchStep): string {
  return t(`research.step.${step}` as MessageKey);
}

export function stepHint(step: ResearchStep): string {
  return t(`research.step.${step}.hint` as MessageKey);
}

export interface ResearchStepView {
  state: PhaseState | "waiting";
  detail: string;
}

export type ResearchView = Record<ResearchStep, ResearchStepView>;

export function emptyResearch(): ResearchView {
  return Object.fromEntries(
    RESEARCH_STEPS.map((s) => [s, { state: "waiting", detail: "" }]),
  ) as unknown as ResearchView;
}

const ROLES = [
  "security-reviewer",
  "database-reviewer",
  "code-reviewer",
  "e2e-runner",
  "tdd-guide",
  "architect",
  "planner",
  "build-error-resolver",
  "refactor-cleaner",
  "doc-updater",
  "performance-optimizer",
];

/** Fachleute in Alltagssprache statt interner Agentennamen. */
export function roleLabel(role: string): string {
  const key = role.trim().toLowerCase();
  if (ROLES.includes(key)) return t(`research.role.${key}` as MessageKey);
  const pretty = key.replace(/[-_]+/g, " ").trim();
  return pretty ? pretty[0].toUpperCase() + pretty.slice(1) : role;
}

const SKILL_KEYS: Partial<Record<SkillState, MessageKey>> = {
  installed: "research.skill.installed",
  added: "research.skill.added",
  missing: "research.skill.missing",
  "not-available": "research.skill.notAvailable",
};

export function skillLabel(state: SkillState): string {
  const key = SKILL_KEYS[state];
  return key ? t(key) : "";
}

export function ludmanagerBadge(info: LudmanagerInfo | null): { text: string; tone: string } {
  switch (info?.status.state) {
    case "active":
      return { text: t("ludmanager.badge.active"), tone: "ui-ok" };
    case "invalid-key":
      return { text: t("ludmanager.badge.invalid"), tone: "ui-err" };
    case "no-subscription":
      return { text: t("ludmanager.badge.noSubscription"), tone: "ui-warn" };
    case "unavailable":
      return { text: t("ludmanager.badge.unavailable"), tone: "ui-warn" };
    case "locked":
      return { text: t("ludmanager.badge.locked"), tone: "ui-neutral" };
    default:
      return { text: t("ludmanager.badge.checking"), tone: "ui-neutral" };
  }
}

export function applyResearchEvent(view: ResearchView, event: ResearchEvent): void {
  if (event.kind !== "step") return;
  const s = view[event.step];
  s.state = event.state;
  if (event.detail || event.state !== "running") s.detail = event.detail;
}
