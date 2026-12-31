// Dauer und Kosten der ersten Fassung (ADR-0111). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/journey/effort.rs.
import { parseLimit } from "#lib/budget.svelte";
import { duration } from "#lib/duration";
import type { QuotaWindow } from "#lib/harness";
import { formatNumber, t } from "#lib/i18n/index.svelte";

export interface Span {
  from: number;
  to: number;
}

export type Limit = { unit: "cents" | "minutes"; max: number };

/** Wie der Anbieter eines Agenten abrechnet. */
export type Billing = "usage" | "plan" | "own" | "unknown";

export interface Forecast {
  billing: Billing;
  minutes: Span;
  cents: Span | null;
  /** Aus so vielen eigenen Produkten. Null heißt grob geschätzt. */
  learned_from: number;
  limit: Limit;
  /** So viele frühere Schätzungen ließen sich prüfen, und so viele trafen. */
  judged?: number;
  hits?: number;
}

export interface Effort {
  spent: { seconds: number; cents: number | null };
  done: boolean;
  forecast: Forecast | null;
  limit: Limit | null;
  wishes: number;
  /** Je Zahl der Funktionen eine Schätzung, die erste für eine. */
  choices: Forecast[];
  /** Nach den fertigen Schritten nachgeführt, was am Ende zu erwarten ist. */
  outlook?: { minutes: Span; cents: Span | null } | null;
  quota: QuotaWindow[];
}

/** Ganze Dollar ohne Nachkommastellen, sonst wirkt eine Schätzung genau. */
export function money(cents: number): string {
  const digits = cents % 100 === 0 ? 0 : 2;
  return formatNumber(cents / 100, { style: "currency", currency: "USD", minimumFractionDigits: digits, maximumFractionDigits: digits });
}

const span = ({ from, to }: Span, show: (n: number) => string) => t("effort.span", { from: show(from), to: show(to) });

export const timeSpan = (forecast: Pick<Forecast, "minutes">) => span(forecast.minutes, duration);
export const costSpan = (forecast: Pick<Forecast, "cents">) => forecast.cents && span(forecast.cents, money);

export const limitText = (limit: Limit) => (limit.unit === "cents" ? money(limit.max) : duration(limit.max));

/** Zählt hier Geld? Beim Abo und beim eigenen Modell wären Dollar nur ein Rechenwert. */
export const paid = (forecast: Forecast | null) => forecast?.billing === "usage" || forecast?.billing === "unknown";

/** Worauf sich die Schätzung stützt und was sie bedeutet, in ganzen Sätzen. */
export function notes(forecast: Forecast): string[] {
  const { billing, cents, learned_from: count } = forecast;
  const list = [count > 0 ? t("effort.learned", { count }) : t("effort.rough")];
  if (forecast.judged) list.push(t("effort.hits", { count: forecast.judged, hits: forecast.hits ?? 0 }));
  list.push(t("effort.breaks"));
  if (billing === "plan") list.push(t("effort.plan"));
  else if (billing === "own") list.push(t("effort.own"));
  else if (!cents) list.push(t("effort.unpriced"));
  else if (billing === "unknown") list.push(t("effort.unknown"));
  return list;
}

/** Womit am Ende jetzt zu rechnen ist, wenn schon ein Schritt fertig ist. */
export function outlookText({ outlook, forecast }: Effort): string | null {
  if (!outlook) return null;
  const cost = paid(forecast) && costSpan(outlook);
  const time = timeSpan(outlook);
  return cost ? t("effort.outlookCost", { time, cost }) : t("effort.outlook", { time });
}

/** Ist schon mehr verbraucht als geschätzt? */
export function exceeded({ spent, forecast }: Effort): string | null {
  if (!forecast) return null;
  if (paid(forecast) && forecast.cents && (spent.cents ?? 0) > forecast.cents.to) return t("effort.overCost");
  return spent.seconds / 60 > forecast.minutes.to ? t("effort.over") : null;
}

/** Zahl im Eingabefeld: Dollar oder Stunden. */
export const shownLimit = ({ unit, max }: Limit) => (unit === "cents" ? max / 100 : max / 60);

/** `null`, wenn keine brauchbare Zahl dasteht. */
export function readLimit(unit: Limit["unit"], input: string | number | null | undefined): Limit | null {
  const value = parseLimit(input, unit === "cents" ? 100 : 60);
  const max = Math.round(value ?? 0);
  return Number.isFinite(max) && max > 0 ? { unit, max } : null;
}
