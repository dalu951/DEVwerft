import type { CiResult, Form, ProductChange, Trigger } from "#lib/automations";
import { clock, dayName, LAST_DAY, triggerForm } from "#lib/automations";
import { withBudget } from "#lib/budget.svelte";
import type { HarnessKind } from "#lib/harness";
import { t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

// Automationen in eigenen Worten (ADR-0121). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/automation/words. Verstanden wird nur dort.

export interface Clock {
  hour: number;
  minute: number;
}

export type Kind = Trigger["kind"];
export type Ask = "trigger" | "days" | "time" | "ci" | "month-day" | "product" | "after";
export type Why = "missing" | "vague" | "half-day" | "midnight" | "several" | "once" | "rhythm" | "except" | "period" | "event";

/** Was auf Rückfragen schon geantwortet ist. Es geht dem Satz vor. */
export interface Answers {
  kind?: Kind | null;
  days?: number[] | null;
  time?: Clock | null;
  ci?: CiResult | null;
  month_day?: number | null;
  product?: ProductChange | null;
  after?: string | null;
  likely?: Clock[];
  task?: string | null;
}

export interface Question {
  state: "question";
  ask: Ask;
  why: Why;
  times: Clock[];
  days: number[][];
  kinds: Kind[];
  month_days: number[];
  known: number[] | null;
  known_day: number | null;
}

export type Reading = { state: "understood"; trigger: Trigger; task: string } | Question;

export const wordsApi = {
  read: (sentence: string, answers: Answers) => invoke<Reading>("automation_read", { sentence, answers }),
  ask: (project: string, harness: HarnessKind, sentence: string) =>
    withBudget(project, (overBudget) => invoke<Answers>("automation_ask", { project, harness, sentence, overBudget })),
};

/** Warum DEVwerft fragt. Welche Paare es gibt, steht in `words::understand`. */
export function questionText({ ask, why }: Question): string {
  if (ask === "ci" || ask === "product" || ask === "after") return t(`automations.ask.${ask}`);
  if (ask === "month-day") {
    if (why === "several" || why === "except" || why === "period") return t(`automations.ask.monthDay.${why}`);
    return t("automations.ask.monthDay.missing");
  }
  if (ask === "trigger") return t(why === "event" ? "automations.ask.event" : "automations.ask.both");
  if (ask === "time") {
    if (why === "half-day" || why === "midnight" || why === "several" || why === "vague") return t(`automations.ask.time.${why}`);
    return t("automations.ask.time.missing");
  }
  if (why === "once" || why === "several" || why === "rhythm" || why === "except" || why === "period") return t(`automations.ask.days.${why}`);
  return t("automations.ask.days.missing");
}

/** Hilft hier ein Agent weiter? Nur, wenn DEVwerft im Satz nichts gefunden hat. */
export const agentHelps = (question: Question, answers: Answers) =>
  question.ask === "days" && question.why === "missing" && !answers.kind;

export function daysText(days: number[]): string {
  const key = days.join("");
  if (key === "0123456") return t("automations.days.daily");
  if (key === "01234") return t("automations.days.workdays");
  if (days.length === 1) return t("automations.days.one", { day: dayName(days[0], "long") });
  return days.map((day) => dayName(day, "long")).join(", ");
}

/** Ein Tag im Monat, z. B. „Am 15. jedes Monats“. */
export const monthDayText = (day: number) => (day === LAST_DAY ? t("automations.monthDay.last") : t("automations.monthDay.one", { day }));

export const timeText = (time: Clock) => t("automations.clock", { time: clock(time) });

export function parseClock(text: string): Clock | null {
  const [hour, minute] = text.split(":").map(Number);
  return text && Number.isInteger(hour) && Number.isInteger(minute) ? { hour, minute } : null;
}

/** Vorlagen zum Anklicken. Name und Auftrag stehen in den Texten. */
export const TEMPLATES = [
  { key: "daily", trigger: { kind: "schedule", days: [0, 1, 2, 3, 4, 5, 6], hour: 9, minute: 0 } },
  { key: "questions", trigger: { kind: "schedule", days: [0], hour: 8, minute: 0 } },
  { key: "week", trigger: { kind: "schedule", days: [4], hour: 16, minute: 0 } },
  { key: "leftovers", trigger: { kind: "schedule", days: [3], hour: 10, minute: 0 } },
  { key: "month", trigger: { kind: "monthly", day: 1, hour: 9, minute: 0 } },
  { key: "tests", trigger: { kind: "schedule", days: [1], hour: 10, minute: 0 } },
  { key: "docs", trigger: { kind: "schedule", days: [2], hour: 10, minute: 0 } },
  { key: "issue", trigger: { kind: "issue", contains: "", mine_only: false } },
  { key: "comment", trigger: { kind: "comment", contains: "", mine_only: false } },
  { key: "ci", trigger: { kind: "ci", on: "red" } },
  { key: "product", trigger: { kind: "product", on: "down" } },
  { key: "release", trigger: { kind: "release" } },
] as const satisfies { key: string; trigger: Trigger }[];

export type Template = (typeof TEMPLATES)[number];

export const templateForm = ({ key, trigger }: Template): Partial<Form> => ({
  ...triggerForm(trigger),
  name: t(`automations.example.${key}`),
  task: t(`automations.example.${key}Task`),
});
