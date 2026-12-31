// Spiegel von devwerft_core::foreign (ADR-0046): was in fremden Texten versteckt
// war und deshalb nicht zum Agenten ging.
export type ForeignSource = "issue" | "pull-request" | "comment" | "ci-log" | "knowledge" | "commits" | "page" | "guide" | "agent" | "care" | "report";

export interface Hidden {
  source: ForeignSource;
  kind: "text" | "characters";
  text: string;
}

/** Fügt neue Stellen an, jede nur einmal. */
export function mergeHidden(known: Hidden[], added: Hidden[]): Hidden[] {
  const same = (a: Hidden, b: Hidden) => a.source === b.source && a.kind === b.kind && a.text === b.text;
  return added.reduce((all, item) => (all.some((h) => same(h, item)) ? all : [...all, item]), known);
}
