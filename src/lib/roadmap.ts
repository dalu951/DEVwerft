import { i18n, labels, t, said } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/roadmap
export type TaskStatus = "open" | "in_progress" | "done" | "blocked";
export type Priority = "high" | "normal" | "low";
export type PhaseKind = "work" | "test" | "support" | "legal";
export type GateKind = "gate" | "go_live";
export type Level = "low" | "medium" | "high";
export type EvidenceKind = "commit" | "pull_request" | "manual";
export type Health = "on_track" | "tight" | "late" | "open";
export type Severity = "info" | "warning" | "critical";
export type Placement =
  | { kind: "stage"; stage: number }
  | { kind: "ongoing" }
  | { kind: "later" }
  | { kind: "clarify" }
  | { kind: "out_of_scope" };

export interface Meta {
  title: string;
  eyebrow: string;
  subtitle: string;
  status: string;
  owner: string;
  note: string;
  updated?: string;
}
export interface Capacity { hours_per_week: number; days_per_week: number; buffer: number }
export interface Pause { label: string; from: string; to: string }
export interface Goal { label: string; date?: string; detail: string; primary: boolean }
export interface Lane { id: string; label: string }
export interface Stage { id: number; short: string; label: string; date?: string; detail: string }
export interface Phase {
  id: string;
  name: string;
  short: string;
  lane?: string;
  stage?: number;
  kind: PhaseKind;
  goal: string;
  deliverables: string[];
  done_when: string[];
  depends_on: string[];
  notes: string[];
  from?: string;
  to?: string;
  fixed: boolean;
}
export interface Evidence { kind: EvidenceKind; reference: string; note?: string }
export interface Task {
  id: string;
  phase: string;
  parent?: string;
  title: string;
  description: string;
  acceptance: string[];
  estimate_hours: number;
  depends_on: string[];
  priority: Priority;
  status: TaskStatus;
  branch?: string;
  blocked_reason?: string;
  started?: string;
  finished?: string;
  evidence: Evidence[];
}
export interface Gate { date: string; label: string; kind: GateKind; phase?: string }
export interface Decision {
  question: string;
  owner: string;
  due?: string;
  impact: string;
  answer?: string;
  decided?: string;
}
export interface Risk { risk: string; probability: Level; impact: Level; mitigation: string; owner: string }
export interface RequirementGroup { title: string; items: { text: string; placement: Placement }[] }
export interface Guardrail { title: string; items: string[] }
export interface Roadmap {
  schema: number;
  meta: Meta;
  start: string;
  deadline?: string;
  capacity: Capacity;
  pauses: Pause[];
  goals: Goal[];
  lanes: Lane[];
  stages: Stage[];
  phases: Phase[];
  tasks: Task[];
  milestones: Gate[];
  decisions: Decision[];
  risks: Risk[];
  requirements: RequirementGroup[];
  guardrails: Guardrail[];
  sources: string[];
  history: { date: string; text: string }[];
}

export interface TaskDates { id: string; start: string; end: string; hours: number }
export interface PhaseDates { id: string; from: string; to: string; progress: number; done: boolean }
export interface StageForecast {
  id: number;
  short: string;
  target: string | null;
  forecast: string | null;
  slack_days: number | null;
  health: Health;
}
export interface Facts {
  progress: number;
  hours_done: number;
  hours_left: number;
  tasks_done: number;
  tasks_total: number;
  weeks_to_next_stage: number | null;
  open_questions: number;
  requirements_total: number;
  requirements_by_stage: [number, number][];
  blocked_tasks: number;
  finish: string | null;
}
export interface Schedule {
  today: string;
  tasks: TaskDates[];
  phases: PhaseDates[];
  stages: StageForecast[];
  facts: Facts;
}
export interface Finding { severity: Severity; text: string; subject?: string }
export interface Refresh {
  roadmap: Roadmap;
  schedule: Schedule;
  findings: Finding[];
  changes: string[];
  /** So viele offene PRs des Dienstes flossen ein; null = Dienst nicht erreichbar. */
  open_prs?: number | null;
  /** Warum der Dienst nicht gefragt werden konnte. */
  pr_note?: string | null;
}
export interface TemplateImport { roadmap: Roadmap; warnings: string[] }
export interface Draft { roadmap: Roadmap; schedule: Schedule; added_tasks: string[]; removed_tasks: string[] }
export interface NextTask {
  id: string;
  title: string;
  description: string;
  acceptance: string[];
  estimate_hours: number;
  phase_id: string;
  phase_name: string;
  stage: string;
  resume: boolean;
  branch: string;
  brief: string;
}
export interface PlanRequest {
  title: string;
  goals: Goal[];
  start: string;
  deadline: string | null;
  capacity: Capacity;
  pauses: Pause[];
  context: string;
}

export const roadmap = {
  refresh: (repo: string) => invoke<Refresh | null>("roadmap_refresh", { repo, openPrs: null }),
  planningBrief: (request: PlanRequest) => invoke<string>("roadmap_planning_brief", { request }),
  maintenanceBrief: (repo: string) => invoke<string>("roadmap_maintenance_brief", { repo }),
  hasDraft: (repo: string) => invoke<boolean>("roadmap_has_draft", { repo }),
  loadDraft: (repo: string, request: PlanRequest | null) => invoke<Draft>("roadmap_load_draft", { repo, request }),
  acceptDraft: (repo: string, request: PlanRequest | null) => invoke<void>("roadmap_accept_draft", { repo, request }),
  discardDraft: (repo: string) => invoke<void>("roadmap_discard_draft", { repo }),
  answerDecision: (repo: string, index: number, answer: string) =>
    invoke<void>("roadmap_answer_decision", { repo, index, answer }),
  nextTasks: (repo: string, limit = 3) => invoke<NextTask[]>("roadmap_next_tasks", { repo, limit }),
  /** Roadmap-Vorlage (HTML oder JSON) importieren; die bisherige bleibt für „Rückgängig“. */
  importTemplate: (repo: string, file: string) => invoke<TemplateImport>("roadmap_import", { repo, file }),
  exportTemplate: (repo: string, file: string, format: "html" | "json") =>
    invoke<void>("roadmap_export", { repo, file, format }),
};

// Datumshilfen (alle Daten als JJJJ-MM-TT, gerechnet in UTC)
const DAY = 86_400_000;
const WD: Record<"de" | "en", string[]> = {
  de: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
  en: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
};
export const parse = (s: string) => {
  const [y, m, d] = s.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d));
};
export const iso = (d: Date) => d.toISOString().slice(0, 10);
const pad = (n: number) => String(n).padStart(2, "0");
export const fmt = (s: string) => {
  const d = parse(s);
  if (i18n.locale === "en") return d.toLocaleDateString("en", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
  return `${pad(d.getUTCDate())}.${pad(d.getUTCMonth() + 1)}.${d.getUTCFullYear()}`;
};
export const fmtShort = (s: string) => {
  const d = parse(s);
  if (i18n.locale === "en") return d.toLocaleDateString("en", { day: "numeric", month: "short", timeZone: "UTC" });
  return `${pad(d.getUTCDate())}.${pad(d.getUTCMonth() + 1)}.`;
};
export const weekday = (s: string) => WD[i18n.locale][parse(s).getUTCDay()];
export const addDays = (d: Date, n: number) => new Date(d.getTime() + n * DAY);
export const monday = (d: Date) => addDays(d, -((d.getUTCDay() + 6) % 7));
export const kw = (d: Date) => {
  const thursday = addDays(d, 3 - ((d.getUTCDay() + 6) % 7));
  const y0 = Date.UTC(thursday.getUTCFullYear(), 0, 1);
  return Math.ceil(((thursday.getTime() - y0) / DAY + 1) / 7);
};
export const daysBetween = (a: string, b: string) => Math.round((parse(b).getTime() - parse(a).getTime()) / DAY);
export const relative = (date: string, today: string) => {
  const x = daysBetween(today, date);
  if (x === 0) return t("date.today");
  if (x === 1) return t("date.tomorrow");
  if (x === -1) return t("date.yesterday");
  return x > 0 ? t("date.inDays", { count: x }) : t("date.daysAgo", { count: -x });
};
export const range = (a: string, b: string) =>
  t("date.range", {
    from: `${weekday(a)} ${parse(a).getUTCFullYear() === parse(b).getUTCFullYear() ? fmtShort(a) : fmt(a)}`,
    to: `${weekday(b)} ${fmt(b)}`,
  });

export const statusLabel = labels<TaskStatus>("status");
export const levelLabel = labels<Level>("level");
export const healthLabel = labels<Health>("rhealth");
export const placementLabel = (p: Placement, stages: Stage[]) => {
  switch (p.kind) {
    case "stage":
      return stages.find((s) => s.id === p.stage)?.short ?? t("placement.stage", { n: p.stage });
    case "ongoing":
    case "later":
    case "clarify":
    case "out_of_scope":
      return t(`placement.${p.kind}`);
  }
};

// Änderungen (crates/devwerft-core/src/roadmap/edit.rs)
export type Change =
  | { op: "add_task"; task: Partial<Task> & { id: string; phase: string; title: string; estimate_hours: number } }
  | {
      op: "update_task";
      id: string;
      title?: string;
      description?: string;
      acceptance?: string[];
      estimate_hours?: number;
      depends_on?: string[];
      priority?: Priority;
      phase?: string;
      parent?: string;
    }
  | { op: "remove_task"; id: string }
  | { op: "add_phase"; phase: Partial<Phase> & { id: string; name: string; goal: string }; after?: string }
  | { op: "update_phase"; id: string; name?: string; goal?: string; deliverables?: string[]; done_when?: string[] }
  | { op: "remove_phase"; id: string }
  | { op: "add_goal"; goal: Goal }
  | { op: "update_goal"; index: number; goal: Goal }
  | { op: "remove_goal"; index: number }
  | { op: "update_stage"; id: number; label?: string; detail?: string; date?: string };

export interface Applied { lines: string[]; phases: string[]; needs_ripple: boolean }
export interface Edited { applied: Applied; ripple_brief: string | null }

export const roadmapEdit = {
  edit: (repo: string, changes: Change[]) => invoke<Edited>("roadmap_edit", { repo, changes }),
  applyAgentChanges: (repo: string) => invoke<Applied>("roadmap_apply_agent_changes", { repo }),
  undo: (repo: string) => invoke<void>("roadmap_undo", { repo }),
  undoSteps: (repo: string) => invoke<number>("roadmap_undo_steps", { repo }),
  nextTaskId: (repo: string) => invoke<string>("roadmap_next_task_id", { repo }),
};

/** Fasst Agenten-Ereignisse zu einer kurzen Statuszeile zusammen. */
export function agentLine(event: { kind: string; name?: string; detail?: string; text?: string; message?: string }) {
  switch (event.kind) {
    case "tool":
      return `${event.name ?? t("roadmap.working")} ${event.detail ?? ""}`.trim();
    case "text":
      return (event.text ?? "").split("\n")[0].slice(0, 140);
    case "notice":
      return said(event.message ?? "");
    default:
      return "";
  }
}
