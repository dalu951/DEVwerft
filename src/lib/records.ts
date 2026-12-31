// Einträge eines Produkts ansehen und berichtigen (ADR-0134). Spiegel der
// Rust-Typen aus crates/devwerft-core/src/vault/table.rs.
import { formatSize } from "#lib/files";
import { formatNumber, i18n, t, type MessageKey } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

/** So viele Einträge stehen auf einer Seite, wie `PAGE` im Kern. */
export const PAGE = 50;

export interface Column {
  name: string;
  kind: "text" | "number" | "flag" | "choice" | "link" | "key";
  choices: string[];
  required: boolean;
  editable: boolean;
}

export interface Table {
  name: string;
  entries: number;
  columns: Column[];
  /** Spalten, die verborgen bleiben, etwa Passwörter. */
  hidden: number;
  editable: boolean;
}

export interface Cell {
  text: string | null;
  /** Größe einer Datei, die im Feld liegt. */
  bytes: number | null;
  /** Der Rest eines langen Texts fehlt. */
  cut: boolean;
  /** Der Name des Eintrags, auf den das Feld verweist. */
  label: string | null;
}

export interface Page {
  total: number;
  lines: { id: string | null; cells: Cell[] }[];
}

export interface Query {
  table: string;
  search: string;
  sort: string | null;
  descending: boolean;
  from: number;
}

export interface Entry {
  id: string;
  seal: string;
  cells: Cell[];
}

export interface Target {
  table: string;
  id: string;
  seal: string;
}

export type Values = Record<string, string | null>;

export const recordsApi = {
  tables: (project: string) => invoke<Table[]>("records_tables", { project }),
  page: (project: string, query: Query) => invoke<Page>("records_page", { project, query }),
  entry: (project: string, table: string, id: string) => invoke<Entry>("records_entry", { project, table, id }),
  attached: (project: string, target: Target) => invoke<Record<string, number>>("records_attached", { project, target }),
  change: (project: string, target: Target, values: Values) => invoke<void>("records_change", { project, target, values }),
  remove: (project: string, target: Target) => invoke<void>("records_delete", { project, target }),
};

/** `dueDate` und `due_date` werden zu `due_date`. */
const snake = (name: string) => name.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();

function known(name: string): string | null {
  const key = `records.word.${name}` as MessageKey;
  const text = t(key);
  return text === key ? null : text;
}

/**
 * Ein verständlicher Name für eine Tabelle oder Spalte. Agenten benennen sie meist englisch.
 * Unbekannte Namen bleiben, nur ohne Unterstriche.
 */
export function nameOf(name: string): string {
  const plain = snake(name).replace(/^_+|_+$/g, "");
  const found = known(plain) ?? known(plain.replace(/_id$/, ""));
  if (found) return found;
  const words = plain.replace(/_id$/, "").replaceAll("_", " ").trim();
  return words ? words[0].toUpperCase() + words.slice(1) : name;
}

const DAY = /^\d{4}-\d{2}-\d{2}$/;
const MOMENT = /^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}/;

function when(column: Column, text: string): string | null {
  if (column.kind === "number") {
    // Millisekunden seit 1970, erkennbar am Namen und an der Größe.
    const at = /(_at|_on|date|until)$/.test(snake(column.name)) ? Number(text) : 0;
    return at > 1e12 && at < 1e13 ? moment(new Date(at)) : null;
  }
  if (DAY.test(text)) {
    const day = new Date(`${text}T00:00:00`);
    return isNaN(day.getTime()) ? null : day.toLocaleDateString(i18n.locale, { dateStyle: "medium" });
  }
  if (!MOMENT.test(text)) return null;
  const at = new Date(text.replace(" ", "T"));
  return isNaN(at.getTime()) ? null : moment(at);
}

const moment = (at: Date) => at.toLocaleString(i18n.locale, { dateStyle: "short", timeStyle: "short" });

/** Eine Zahl so geschrieben wie in der Sprache der Oberfläche, ohne sie zu runden. */
const digits = (text: string) => (i18n.locale === "de" ? text.replace(".", ",") : text);

/** Was in der Liste steht. */
export function show(column: Column, cell: Cell): string {
  if (cell.bytes !== null) return t("records.file", { size: formatSize(cell.bytes) });
  if (cell.label !== null) return cell.label;
  if (cell.text === null) return "–";
  if (column.kind === "flag") return flag(cell.text);
  const date = when(column, cell.text);
  if (date) return date;
  if (column.kind === "number") return digits(cell.text);
  return cell.cut ? `${cell.text} …` : cell.text;
}

function flag(value: string): string {
  if (value === "1") return t("records.yes");
  return value === "0" ? t("records.no") : value;
}

/** Die Spalten, die einem Menschen etwas sagen. */
export const visible = (table: Table) => table.columns.map((column, at) => ({ column, at })).filter(({ column }) => column.kind !== "key");

/** Womit sich ein Eintrag ansprechen lässt: sein erster Text. */
export function titleOf(table: Table, cells: Cell[]): string {
  const named = visible(table).filter(({ column, at }) => column.kind === "text" && cells[at].text?.trim());
  const first = named[0] ?? visible(table).find(({ at }) => cells[at].text !== null || cells[at].label !== null);
  if (!first) return t("records.entry");
  const text = show(first.column, cells[first.at]);
  return text.length > 60 ? `${text.slice(0, 59)}…` : text;
}

/** Lässt sich dieses Feld hier ändern? Dateien und sehr lange Texte nicht. */
export const fixed = (column: Column, cell: Cell) => !column.editable || cell.bytes !== null || cell.cut;

/** Was beim Öffnen im Eingabefeld steht. */
export function toInput(column: Column, cell: Cell): string {
  const text = cell.text ?? "";
  return column.kind === "number" ? digits(text) : text;
}

/** Auswahl für Felder mit festen Werten. Der jetzige Wert ist immer dabei. */
export function options(column: Column, cell: Cell): { value: string; text: string }[] {
  const values = column.kind === "flag" ? ["1", "0"] : [...column.choices];
  if (cell.text !== null && !values.includes(cell.text)) values.push(cell.text);
  const list = values.map((value) => ({ value, text: column.kind === "flag" ? flag(value) : value }));
  return column.required && cell.text !== null ? list : [{ value: "", text: "–" }, ...list];
}

export const isLong = (column: Column, cell: Cell) =>
  column.kind === "text" &&
  ((cell.text?.length ?? 0) > 60 || !!cell.text?.includes("\n") || /(note|description|content|body|text|comment|notiz|beschreibung)s?$/.test(snake(column.name)));

/** Nur was sich gegenüber dem geöffneten Eintrag geändert hat. */
export function changes(table: Table, entry: Entry, draft: Record<string, string>): Values {
  const values: Values = {};
  table.columns.forEach((column, at) => {
    const cell = entry.cells[at];
    const input = draft[column.name];
    if (input === undefined || fixed(column, cell) || input === toInput(column, cell)) return;
    if (input === "" && (!column.required || column.kind !== "text")) values[column.name] = null;
    else values[column.name] = column.kind === "number" && i18n.locale === "de" ? input.replace(",", ".") : input;
  });
  return values;
}

/** „1 bis 50 von 1.234“ */
export function rangeText(from: number, page: Page): string {
  if (!page.total) return t("records.none");
  const first = Math.min(from + 1, page.total);
  return t("records.range", { from: first, to: from + page.lines.length, total: page.total });
}

/** Was mit einem Eintrag noch verschwindet, als Aufzählung. */
export const attachedText = (attached: Record<string, number>) =>
  Object.entries(attached)
    .map(([name, count]) => `${nameOf(name)} (${formatNumber(count)})`)
    .join(", ");
