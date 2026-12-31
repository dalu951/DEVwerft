// Vorlieben über Produkte hinweg (ADR-0146). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/journey/taste.rs.
import type { DesignChoice } from "#lib/design";
import { i18n, t, type MessageKey } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

export interface Liking {
  id: string;
  text: string;
  /** Fehlt bei eigenen Sätzen, die DEVwerft nicht zuordnen kann. */
  topic?: string;
}

export interface Suggestion {
  topic: string;
  /** Produkte, in denen der Wunsch vorkam. */
  products: string[];
}

export const tasteApi = {
  /** Mit `project` nur Vorschläge, um die es auch dort geht. */
  get: (project: string | null) => invoke<{ likings: Liking[]; suggestion: Suggestion | null }>("taste_get", { project }),
  add: (text: string) => invoke<Liking[]>("taste_add", { text }),
  edit: (id: string, text: string) => invoke<Liking[]>("taste_edit", { id, text }),
  remove: (id: string) => invoke<Liking[]>("taste_remove", { id }),
  decline: (topic: string) => invoke<Liking[]>("taste_decline", { topic }),
  dress: (choice: DesignChoice, ids: string[]) => invoke<DesignChoice>("taste_dress", { choice, ids }),
};

/** Der Satz, den DEVwerft sich nach einem Ja merkt. */
export const topicText = (topic: string) => t(`taste.topic.${topic}` as MessageKey);

/** So viele Produkte nennt der Vorschlag, die neuesten. */
const NAMED = 3;

export function productNames(products: string[]): string {
  const quoted = [...new Set(products)].slice(-NAMED).map((name) => (i18n.locale === "en" ? `“${name}”` : `„${name}“`));
  return new Intl.ListFormat(i18n.locale, { type: "conjunction" }).format(quoted);
}

/** Was für ein neues Produkt gilt: alles, was niemand abgewählt hat. */
export const applying = (likings: Liking[], off: string[]) => likings.map((l) => l.id).filter((id) => !off.includes(id));
