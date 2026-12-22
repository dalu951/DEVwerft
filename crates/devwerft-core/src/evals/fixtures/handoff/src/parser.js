import { DEFAULT_CONFIG } from "./config.js";

/**
 * Parses lines like "item:amount" into objects { item, amount }.
 */
export function parseEntries(text, config = DEFAULT_CONFIG) {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      const [item, amountRaw] = line.split(":");
      return {
        item: item.trim(),
        amount: Number(amountRaw),
      };
    });
}
