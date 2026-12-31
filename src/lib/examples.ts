// Beispielideen für das leere Feld in „Mein Produkt“ (ADR-0135).
// `crates/devwerft-core/tests/example_ideas.rs` prüft dieselbe Liste gegen die
// Bausteine, `needs` nennt, was der Baustein dafür mitbringen muss.
import list from "#lib/exampleIdeas.json";
import { t, type MessageKey } from "#lib/i18n/index.svelte";
import { suggestName } from "#lib/journey";

export const GROUPS = ["family", "club", "business"] as const;

export interface Example {
  id: string;
  name: string;
  text: string;
}

/** Die Ideen einer Gruppe in der Sprache der Oberfläche. */
export function examplesOf(group: (typeof GROUPS)[number]): Example[] {
  return list
    .filter((e) => e.group === group)
    .map(({ id }) => {
      const text = t(`examples.${id}` as MessageKey);
      return { id, name: suggestName(text), text };
    });
}
