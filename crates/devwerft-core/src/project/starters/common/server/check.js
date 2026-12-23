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
