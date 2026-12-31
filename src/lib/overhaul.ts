// Große Umstellungen in „Mein Produkt“ (ADR-0141), ohne Fachwörter erklärt.
// Spiegel der Rust-Typen aus crates/devwerft-core/src/journey/overhaul.rs.
import { costSpan, timeSpan, type Billing, type Span } from "#lib/effort";
import { t } from "#lib/i18n/index.svelte";

export interface Jump {
  name: string;
  current: string;
  target: string;
}

export interface Guess {
  billing: Billing;
  minutes: Span;
  cents: Span | null;
}

export interface Suggestion {
  jump: Jump;
  /** Bekannte Sicherheitslücken der jetzigen Fassung. */
  holes: string[];
  guess: Guess | null;
  at: number;
}

export interface Overhaul {
  offer: Suggestion | null;
  /** Zugesagt, aber noch nicht erledigt. */
  wanted: { jump: Jump } | null;
  failed: { jump: Jump; reason: string; at: number } | null;
}

export type OverhaulStage = "setting-up" | "baseline" | "reading" | "planning" | "raising" | "changing" | "checking" | "fixing" | "leftovers";

const STEPS = {
  "setting-up": "copy",
  baseline: "copy",
  reading: "read",
  planning: "read",
  raising: "change",
  changing: "change",
  checking: "check",
  fixing: "change",
  leftovers: "check",
} as const satisfies Record<OverhaulStage, string>;

export const stageText = (stage: OverhaulStage) => t(`overhaul.now.${STEPS[stage]}`);

/** Nur die Zahl, die zählt: 17 und 19 statt 17.0.2 und 19.1.0. */
export function versions({ current, target }: Jump): { from: string; to: string } {
  const [from, to] = [current, target].map((v) => v.split(".")[0]);
  return from === to ? { from: current, to: target } : { from, to };
}

/** Warum es sich lohnt. */
export function reason({ jump, holes }: Suggestion): string {
  const { from, to } = versions(jump);
  if (holes.length) return t("overhaul.why.hole", { name: jump.name, from, to });
  return t("overhaul.why.old", { name: jump.name, from, to });
}

/** Dauer und Kosten, jeweils ein Satz. */
export function price({ billing, minutes, cents }: Guess): string[] {
  const time = t("overhaul.time", { span: timeSpan({ minutes }) });
  if (billing === "plan") return [time, t("overhaul.cost.plan")];
  if (billing === "own") return [time, t("effort.own")];
  const span = costSpan({ cents });
  if (!span) return [time, t("overhaul.cost.unpriced")];
  return [time, t(billing === "usage" ? "overhaul.cost.usage" : "overhaul.cost.unknown", { span })];
}
