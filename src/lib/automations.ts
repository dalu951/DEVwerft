import type { CheckNote } from "#lib/checkReasons";
import { invoke } from "#lib/tauri";
import { listen } from "@tauri-apps/api/event";
import { parseLimit, withBudget } from "#lib/budget.svelte";
import type { Hidden } from "#lib/foreign";
import type { Autonomy, HarnessInfo, HarnessKind } from "#lib/harness";
import { formatDate, i18n, t } from "#lib/i18n/index.svelte";

// Eigene Automationen (ADR-0077). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/automation und src-tauri/src/commands/automation.rs.

export type CiResult = "red" | "green" | "any";
export type ProductChange = "down" | "up" | "any";

/** Der Tag im Monat, den kürzere Monate durch ihren letzten ersetzen. */
export const LAST_DAY = 31;

export type Trigger =
  | { kind: "schedule"; days: number[]; hour: number; minute: number }
  | { kind: "monthly"; day: number; hour: number; minute: number }
  | { kind: "issue" | "comment" | "merged"; contains: string; mine_only: boolean }
  | { kind: "ci"; on: CiResult }
  | { kind: "release" | "care" }
  | { kind: "product"; on: ProductChange }
  /** Kennung der Automation, auf die gewartet wird. */
  | { kind: "after"; automation: string };

export interface Limits {
  runs_per_day: number;
  monthly_usd: number | null;
  monthly_tokens: number | null;
}

export interface Draft {
  project: string;
  name: string;
  task: string;
  trigger: Trigger;
  harness: HarnessKind;
  autonomy: Autonomy;
  limits: Limits;
}

export type RunStatus = "running" | "done" | "failed" | "cancelled" | "interrupted" | "postponed";
export type Cause = "schedule" | "issue" | "comment" | "ci" | "merged" | "release" | "product" | "care" | "after" | "trial";

export interface Run {
  id: string;
  started: number;
  finished: number | null;
  cause: Cause;
  status: RunStatus;
  /** Planmäßiger Termin in Ortszeit, z. B. `2026-12-23T09:00:00`. */
  slot: string | null;
  /** Wiederholt einen Lauf, der an eine Nutzungsgrenze stieß (ADR-0152). */
  again: boolean;
  subjects: string[];
  more: number;
  hidden: Hidden[];
  report: string;
  cost_usd: number | null;
  tokens: { input: number; output: number } | null;
  worktree: string | null;
  files: string[];
  checks: CheckNote[];
}

export interface Automation extends Draft {
  id: string;
  enabled: boolean;
  problem: string | null;
  runs: Run[];
  /** Wann ein Lauf nach einer Nutzungsgrenze neu beginnt, in Unix-Sekunden. */
  resumes: number | null;
  next_run: number | null;
  hold: "runs-per-day" | "budget" | null;
  used: { runs: number; usd: number; tokens: number };
}

export interface Overview {
  automations: Automation[];
  /** Der Autopilot ist angehalten, dann ruhen auch Automationen. */
  paused: boolean;
  /** Läuft die App bei geschlossenem Fenster weiter? */
  background: boolean;
}

/** Ein Auftrag, den der Mensch immer wieder gibt (ADR-0159). */
export interface Suggestion {
  id: string;
  project: string;
  task: string;
  trigger: Trigger;
  harness: HarnessKind;
  /** An so vielen verschiedenen Tagen kam er. */
  days: number;
  at: number;
}

export const automationsApi = {
  list: (project: string) => invoke<Overview>("automations_list", { project }),
  save: (id: string | null, draft: Draft) => invoke<string>("automation_save", { id, draft }),
  /** Die nächsten Termine in Unix-Sekunden, noch vor dem Speichern. */
  next: (trigger: Trigger) => invoke<number[]>("automation_next", { trigger }),
  enable: (id: string, enabled: boolean) => invoke("automation_enable", { id, enabled }),
  remove: (id: string) => invoke("automation_remove", { id }),
  trial: (project: string, id: string) =>
    withBudget(project, (overBudget) => invoke("automation_trial", { id, overBudget })),
  /** Nach der Nutzungsgrenze doch nicht neu beginnen. */
  skip: (id: string) => invoke("automation_skip", { id }),
  stop: (id: string) => invoke("automation_stop", { id }),
  suggestion: (project: string) => invoke<Suggestion | null>("automation_suggestion", { project }),
  /** Abgelehnt oder übernommen: Etwas Ähnliches kommt nicht wieder. */
  settle: (id: string) => invoke("automation_suggestion_settle", { id }),
  onChanged: (changed: () => void) => listen("automations-changed", changed),
};

/** Eingaben im Formular. */
export interface Form {
  name: string;
  task: string;
  kind: Trigger["kind"];
  days: number[];
  time: string;
  contains: string;
  mineOnly: boolean;
  ciOn: CiResult;
  monthDay: number;
  productOn: ProductChange;
  after: string;
  harness: HarnessKind | null;
  autonomy: Autonomy;
  runsPerDay: string | number;
  usd: string | number;
  /** In Millionen, wie beim Budget unter „Modelle“. */
  tokens: string | number;
}

const EVERY_DAY = [0, 1, 2, 3, 4, 5, 6];

export function emptyForm(harness: HarnessKind | null = null): Form {
  return {
    name: "",
    task: "",
    kind: "schedule",
    days: [...EVERY_DAY],
    time: "09:00",
    contains: "",
    mineOnly: false,
    ciOn: "red",
    monthDay: 1,
    productOn: "down",
    after: "",
    harness,
    autonomy: "read-only",
    runsPerDay: 5,
    usd: 5,
    tokens: "",
  };
}

export function formOf(a: Draft): Form {
  const { trigger, limits } = a;
  return {
    ...emptyForm(a.harness),
    name: a.name,
    task: a.task,
    ...triggerForm(trigger),
    autonomy: a.autonomy,
    runsPerDay: limits.runs_per_day,
    usd: limits.monthly_usd ?? "",
    tokens: limits.monthly_tokens === null ? "" : limits.monthly_tokens / 1_000_000,
  };
}

/** Der Vorschlag als ausgefülltes Formular. Mehr als lesen darf der Agent erst, wenn der Mensch es wählt. */
export const suggestedForm = ({ task, trigger, harness }: Suggestion): Partial<Form> => ({ ...triggerForm(trigger), task, harness });

/** Der Auslöser, wie ihn das Formular zeigt. */
export function triggerForm(trigger: Trigger): Partial<Form> {
  const { kind } = trigger;
  switch (kind) {
    case "schedule":
      return { kind, days: [...trigger.days], time: clock(trigger) };
    case "monthly":
      return { kind, monthDay: trigger.day, time: clock(trigger) };
    case "ci":
      return { kind, ciOn: trigger.on };
    case "product":
      return { kind, productOn: trigger.on };
    case "after":
      return { kind, after: trigger.automation };
    case "release":
    case "care":
      return { kind };
    default:
      return { kind, contains: trigger.contains, mineOnly: trigger.mine_only };
  }
}

/** `NaN` und Ähnliches weist erst das Backend zurück, dort stehen die Regeln. */
export function draftOf(form: Form, project: string, harness: HarnessKind): Draft {
  const tokens = parseLimit(form.tokens, 1_000_000);
  return {
    project,
    name: form.name.trim(),
    task: form.task.trim(),
    trigger: triggerOf(form),
    harness,
    autonomy: form.autonomy,
    limits: {
      runs_per_day: Math.round(Number(form.runsPerDay)) || 0,
      monthly_usd: parseLimit(form.usd),
      monthly_tokens: tokens === null ? null : Math.round(tokens),
    },
  };
}

export function triggerOf(form: Form): Trigger {
  const { kind } = form;
  const [hour, minute] = form.time.split(":").map((part) => Number(part) || 0);
  const at = { hour, minute: minute ?? 0 };
  switch (kind) {
    case "schedule":
      return { kind, days: [...form.days].sort(), ...at };
    case "monthly":
      return { kind, day: form.monthDay, ...at };
    case "ci":
      return { kind, on: form.ciOn };
    case "product":
      return { kind, on: form.productOn };
    case "after":
      return { kind, automation: form.after };
    case "release":
    case "care":
      return { kind };
    default:
      return { kind, contains: form.contains.trim(), mine_only: form.mineOnly };
  }
}

/** Läuft das nach der Uhr? Dann gibt es nächste Termine. */
export const timed = (kind: Trigger["kind"]) => kind === "schedule" || kind === "monthly";

/** Können bei diesem Anlass Texte anderer dabei sein? Wie `Trigger::is_foreign` in Rust. */
export const foreign = (kind: Trigger["kind"]) => !timed(kind) && kind !== "product";

/** So viele Automationen dürfen höchstens aufeinander folgen. */
export const CHAIN = 3;

type Link = Pick<Automation, "id" | "name" | "trigger">;

/** Auf welche Automationen `id` warten kann, ohne Kreis und ohne zu lange Kette. */
export function predecessors<T extends Link>(all: T[], id: string | null): T[] {
  const next = (from: string) => all.filter((a) => a.trigger.kind === "after" && a.trigger.automation === from);
  // Schon eingeschleppte Kreise enden an der Grenze.
  const below = (from: string, depth = 1): number =>
    depth > CHAIN ? depth : Math.max(depth, ...next(from).map((a) => below(a.id, depth + 1)));
  const above = (a: T): string[] => {
    const ids: string[] = [];
    let at: T | undefined = a;
    while (at && ids.length <= CHAIN) {
      ids.push(at.id);
      const { trigger }: Link = at;
      at = trigger.kind === "after" ? all.find((b) => b.id === trigger.automation) : undefined;
    }
    return ids;
  };
  const length = id === null ? 1 : below(id);
  return all.filter((a) => {
    const before = above(a);
    return (id === null || !before.includes(id)) && before.length + length <= CHAIN;
  });
}

/** Nur Agenten, die auch bloß lesen können: Das braucht der Probelauf. */
export const usable = (all: HarnessInfo[]) => all.filter((h) => h.installed && h.autonomy.includes("read-only"));

/** Wo andere mitschreiben, nie mit freier Hand. */
export function levels(info: HarnessInfo | undefined, kind: Trigger["kind"]): Autonomy[] {
  const all = info?.autonomy ?? [];
  return !foreign(kind) ? all : all.filter((level) => level !== "autonomous");
}

export const clock = (at: { hour: number; minute: number }) =>
  `${String(at.hour).padStart(2, "0")}:${String(at.minute).padStart(2, "0")}`;

/** Wochentag in der Sprache der Oberfläche, 0 = Montag. */
export function dayName(day: number, length: "short" | "long" = "short"): string {
  // Der 1. Januar 2024 war ein Montag.
  return new Date(2024, 0, 1 + day).toLocaleDateString(i18n.locale, { weekday: length });
}

/** Ein Termin mit Wochentag, Datum und Uhrzeit. */
export const whenText = (unix: number) =>
  formatDate(unix * 1000, { weekday: "short", day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });

/** Der Auslöser als Satz, z. B. „Jeden Tag um 09:00 Uhr“. `all` braucht nur, wer auf eine andere wartet. */
export function triggerText(trigger: Trigger, all: Pick<Automation, "id" | "name">[] = []): string {
  if (trigger.kind === "ci") return t(`automations.when.ci.${trigger.on}`);
  if (trigger.kind === "product") return t(`automations.when.product.${trigger.on}`);
  if (trigger.kind === "after") {
    const name = all.find((a) => a.id === trigger.automation)?.name;
    return name === undefined ? t("automations.when.afterLost") : t("automations.when.after", { name });
  }
  if (trigger.kind === "monthly") {
    const time = clock(trigger);
    if (trigger.day === LAST_DAY) return t("automations.when.monthEnd", { time });
    return t("automations.when.monthly", { day: trigger.day, time });
  }
  if (trigger.kind === "schedule") {
    const time = clock(trigger);
    const days = trigger.days.join("");
    if (days === "0123456") return t("automations.when.daily", { time });
    if (days === "01234") return t("automations.when.workdays", { time });
    if (trigger.days.length === 1) return t("automations.when.day", { day: dayName(trigger.days[0], "long"), time });
    return t("automations.when.days", { days: trigger.days.map((d) => dayName(d)).join(", "), time });
  }
  if (!("contains" in trigger)) return t(`automations.when.${trigger.kind}`);
  const { contains, mine_only } = trigger;
  const parts = [t(`automations.when.${trigger.kind}`)];
  if (contains) parts.push(t("automations.when.contains", { text: contains }));
  if (mine_only) parts.push(t("automations.when.mine"));
  return parts.join(", ");
}

export type State = "running" | "off" | "paused" | "problem" | "budget" | "runs-per-day" | "limit" | "on";

export function stateOf(a: Automation, paused: boolean): State {
  if (a.runs.some((r) => r.status === "running")) return "running";
  if (!a.enabled) return "off";
  if (paused) return "paused";
  // Die Läufe für heute halten eine Wiederholung nicht auf, Budget und Hindernisse schon.
  if (a.resumes !== null && a.hold !== "budget" && !a.problem) return "limit";
  return a.hold ?? (a.problem ? "problem" : "on");
}

export const stateTone: Record<State, string> = {
  running: "ui-neutral",
  off: "ui-neutral",
  paused: "ui-warn",
  problem: "ui-warn",
  budget: "ui-warn",
  "runs-per-day": "ui-warn",
  limit: "ui-warn",
  on: "ui-ok",
};

/** Lief der Lauf deutlich nach seinem Termin, weil der Rechner aus war? */
export function late(run: Run): boolean {
  return !run.again && run.slot !== null && run.started - new Date(run.slot).getTime() / 1000 > 10 * 60;
}

/** Nach Änderungen ist etwas rot: Das soll niemand übersehen. */
export const troubled = (run: Run) => run.checks.some((c) => c.outcome === "failed" || c.outcome === "timed-out");
