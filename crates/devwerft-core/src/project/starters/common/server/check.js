// Prüft Angaben von außen. Was hier nicht durchgeht, erreicht die Datenbank nie.
import { Problem } from "./http.js";

export function text(value, label, { max, required = false }) {
  const clean = value === undefined || value === null ? "" : value;
  if (typeof clean !== "string") throw new Problem(400, `${label} ist ungültig.`);
  const trimmed = clean.trim();
  if (required && !trimmed) throw new Problem(400, `${label} fehlt.`);
  if (trimmed.length > max) throw new Problem(400, `${label} ist zu lang, höchstens ${max} Zeichen.`);
  return trimmed;
}

export function yesNo(value, label) {
  if (value === undefined || value === null) return false;
  if (typeof value !== "boolean") throw new Problem(400, `${label} ist ungültig.`);
  return value;
}

const MAX_ROWS = 5000;

/**
 * Prüft eine eingelesene Tabelle Zeile für Zeile mit `check`, bevor irgendetwas gespeichert wird.
 * `body.check` fragt nur nach den Fehlern. Sonst ist schon ein einziger das Ende.
 */
export function tableRows(body, check) {
  const { rows } = body;
  if (!Array.isArray(rows)) throw new Problem(400, "Die Tabelle ist ungültig.");
  if (!rows.length) throw new Problem(400, "In der Tabelle steht nichts.");
  if (rows.length > MAX_ROWS) throw new Problem(400, `Die Tabelle ist zu lang, höchstens ${MAX_ROWS} Zeilen auf einmal.`);
  const items = [];
  const problems = [];
  for (const [i, given] of rows.entries()) {
    try {
      if (!given?.entry || typeof given.entry !== "object") throw new Problem(400, "Die Angaben sind unlesbar.");
      items.push(check(given.entry));
    } catch (error) {
      if (!(error instanceof Problem)) throw error;
      problems.push({ row: Number.isInteger(given?.row) ? given.row : i + 1, message: error.message });
    }
  }
  if (problems.length && body.check !== true) {
    throw new Problem(400, `Zeile ${problems[0].row}: ${problems[0].message} Es wurde nichts übernommen.`);
  }
  return { items, problems };
}
