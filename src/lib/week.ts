// Wochenüberblick (ADR-0147): macht aus den Zahlen des Kerns kurze Sätze und weiß, wo jede
// nachzulesen ist. Spiegel der Rust-Typen aus crates/devwerft-core/src/inbox/week.rs.
import { formatCost, formatTokens, type UsageTotals } from "#lib/history";
import { i18n, t } from "#lib/i18n/index.svelte";
import type { Area } from "#lib/sections";

export type What = "ready" | "step" | "release" | "renewal" | "session" | "flow" | "pin" | "automation" | "care" | "proposal";
export type WeekSource = "usage" | "history" | "products" | "releases" | "lead" | "automations" | "care";

export interface Figure {
  what: What;
  count: number;
  failed: number;
  /** Ältere Einträge sind schon weggefallen. */
  at_least: boolean;
}

export interface ProjectWeek {
  project: string;
  name: string;
  figures: Figure[];
  usage: UsageTotals;
}

export interface Week {
  /** `monday` als `JJJJ-MM-TT`. */
  span: { monday: string; from: number; until: number };
  projects: ProjectWeek[];
  usage: UsageTotals;
  unread: WeekSource[];
}

/** Wohin eine Zahl führt. `project` ist `null` bei Bereichen für alle Projekte. */
export interface Target {
  area: Area;
  project: string | null;
}

const AREAS: Record<What, Area> = {
  ready: "Mein Produkt",
  step: "Mein Produkt",
  release: "Mein Produkt",
  renewal: "Mein Produkt",
  session: "Verlauf",
  flow: "Verlauf",
  pin: "Projektleitung",
  automation: "Automationen",
  care: "Repo-Pflege",
  proposal: "Repo-Pflege",
};
export const areaOf = (what: What): Area => AREAS[what];

export function figureText({ what, count, failed, at_least }: Figure): string {
  const text = t(`week.${what}`, { count });
  const whole = at_least ? t("week.atLeast", { text }) : text;
  return failed ? t("week.failed", { text: whole, count: failed }) : whole;
}

/** Läufe, Kosten und Tokens. Nicht jeder Agent meldet Kosten, dann steht dort, für wie viele Läufe sie gelten. */
export function spentText(usage: UsageTotals): string {
  const cost = formatCost(usage.cost_usd);
  const priced = usage.priced_runs < usage.runs ? t("week.priced", { cost, count: usage.priced_runs }) : cost;
  const tokens = usage.input_tokens + usage.output_tokens;
  return [
    t("week.runs", { count: usage.runs }),
    ...(usage.priced_runs ? [priced] : []),
    ...(tokens ? [t("history.tokens", { n: formatTokens(tokens) })] : []),
  ].join(" · ");
}

export const isQuiet = (week: Week) => !week.projects.length && !week.usage.runs && !week.unread.length;

/** „21.–27. Dezember“ */
export function weekLabel(monday: string): string {
  const [year, month, day] = monday.split("-").map(Number);
  return new Intl.DateTimeFormat(i18n.locale, { day: "numeric", month: "long" }).formatRange(
    new Date(year, month - 1, day),
    new Date(year, month - 1, day + 6),
  );
}
