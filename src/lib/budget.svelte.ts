import { invoke } from "#lib/tauri";
import { formatCost, formatTokens, historyApi, type BudgetConfig } from "#lib/history";
import { t } from "#lib/i18n/index.svelte";
import { ensureTrusted } from "#lib/trust.svelte";

// Bremse vor jedem Agentenstart (ADR-0049). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/history/meter.rs.

export interface BudgetBlock {
  scope: "total" | "project";
  unit: "usd" | "tokens";
  spent: number;
  limit: number;
}

/** Welche Grenze erreicht ist. Ohne Projekt zählt nur das Budget für alles. */
export const checkBudget = (project: string | null) =>
  invoke<BudgetBlock | null>("usage_budget_check", { project });

/** Verbrauch und Grenze, die Einheit steht bei Tokens nur einmal. */
export function amounts(unit: BudgetBlock["unit"], spent: number, limit: number) {
  return unit === "usd"
    ? { spent: formatCost(spent), limit: formatCost(limit) }
    : { spent: formatTokens(spent), limit: t("history.tokens", { n: formatTokens(limit) }) };
}

/** Zum Beispiel: Das Monatsbudget ist aufgebraucht: 12,00 $ von 10,00 $. */
export function blockText(block: BudgetBlock): string {
  return t(block.scope === "total" ? "budget.usedUp" : "budget.usedUpProject", {
    ...amounts(block.unit, block.spent, block.limit),
  });
}

/** Die offene Frage, die `BudgetDialog` zeigt. */
class Question {
  block = $state<BudgetBlock | null>(null);
  #answer: ((yes: boolean) => void) | null = null;

  ask(block: BudgetBlock): Promise<boolean> {
    // Eine neue Frage ersetzt die alte, die dann als abgelehnt gilt.
    this.answer(false);
    this.block = block;
    return new Promise((resolve) => (this.#answer = resolve));
  }

  answer(yes: boolean) {
    const answer = this.#answer;
    this.#answer = null;
    this.block = null;
    answer?.(yes);
  }
}

export const budgetQuestion = new Question();

/**
 * Startet einen Agenten auf Wunsch des Menschen. Neues im Projekt, das von
 * selbst laufen könnte, muss er vorher freigeben (ADR-0051). Ist das Budget
 * aufgebraucht, fragt die App erst nach; `start` erfährt, ob er zugestimmt hat.
 * Die Zustimmung gilt nur für diesen Start. Das Backend prüft selbst noch einmal,
 * eine gescheiterte Vorabfrage darf den Start deshalb nicht verhindern.
 */
export async function withBudget<T>(
  project: string | null,
  start: (overBudget: boolean) => Promise<T>,
): Promise<T> {
  await ensureTrusted(project);
  const block = await checkBudget(project).catch(() => null);
  if (!block) return start(false);
  if (!(await budgetQuestion.ask(block))) throw t("budget.declined");
  return start(true);
}

/** Eine Eingabe in `scale`-Einheiten als Grenze. Leer oder null: keine Grenze. */
export function parseLimit(input: string | number | null | undefined, scale = 1): number | null {
  const text = String(input ?? "").trim().replace(",", ".");
  if (!text) return null;
  const value = Number(text) * scale;
  return value === 0 ? null : value;
}

export const MILLION = 1_000_000;

/** Vorschlag für eine neue Grenze, in Dollar oder Millionen Tokens. */
export function suggestLimit(block: BudgetBlock): number {
  const wanted = Math.max(block.limit * 2, block.spent * 1.5);
  // Tokens auf Zehntausend genau, damit auch kleine Grenzen eine brauchbare Zahl ergeben.
  return block.unit === "usd" ? Math.ceil(wanted) : Math.ceil(wanted / 10_000) / 100;
}

/** Das Budget mit neuer Grenze dort, wo sie erreicht ist. `limit` in Dollar oder Tokens. */
export function raised(config: BudgetConfig, block: BudgetBlock, project: string, limit: number): BudgetConfig {
  if (block.scope === "total") return { ...config, [block.unit === "usd" ? "monthly_usd" : "monthly_tokens"]: limit };
  const key = block.unit === "usd" ? "per_project_usd" : "per_project_tokens";
  return { ...config, [key]: { ...config[key], [project]: limit } };
}

/** Hebt die erreichte Grenze an. Gibt zurück, welche danach noch im Weg steht. */
export async function raiseLimit(block: BudgetBlock, project: string, input: string | number | null): Promise<BudgetBlock | null> {
  const value = parseLimit(input, block.unit === "usd" ? 1 : MILLION);
  if (value === null || !(value > block.spent)) throw t("budget.raiseTooLow");
  const limit = block.unit === "usd" ? value : Math.round(value);
  await historyApi.budgetSave(raised(await historyApi.budgetGet(), block, project, limit));
  return checkBudget(project);
}
