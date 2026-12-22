import { DEFAULT_CONFIG } from "./config.js";

export function formatEntries(entries, config = DEFAULT_CONFIG) {
  const sep = config.delimiter;
  const rows = entries.map((e) => `${e.item}${sep}${e.amount.toFixed(2)}`);
  if (config.includeHeader) {
    return [`item${sep}amount`, ...rows].join("\n");
  }
  return rows.join("\n");
}
