// Tabellen einlesen und speichern. Vor dem Übernehmen zeigt die Seite, was ankommt, und der Server
// prüft jede Zeile. Gespeichert wird nur, was die Liste gerade zeigt.
import { call, element } from "./api.js";
import { columns } from "./columns.js";
import { listed, showEntries } from "./entries.js";
import { guessColumns, onlyNew, readTable, show, toEntries, writeTable } from "./table.js";

const get = (id) => document.getElementById(id);
const file = get("table-file");
const header = get("table-header");
const take = get("table-take");
const MAX_FILE = 5 * 1024 * 1024;
const TOO_BIG = "Die Tabelle ist zu groß. Teile sie in mehrere Dateien auf.";
const SHOWN = 5;
const SHOWN_PROBLEMS = 20;

/** Die gewählte Datei: `{ name, rows, decimal }`. */
let table = null;
let fresh = [];
/** Zählt mit, damit eine überholte Prüfung nichts mehr anzeigt. */
let turn = 0;

/** Vergisst die gewählte Datei, etwa beim Abmelden oder in einer anderen Gruppe. */
export function closeTable() {
  turn++;
  table = null;
  fresh = [];
  file.value = "";
  get("table-check").hidden = true;
  for (const id of ["table-columns", "table-preview", "table-problems", "table-summary", "table-message", "table-done"]) {
    get(id).replaceChildren();
  }
}

function fail(error) {
  get("table-message").textContent = error.status === 413 ? TOO_BIG : error.message;
  if (error.status === 401) document.dispatchEvent(new Event("signed-out"));
}

const count = (n) => (n === 1 ? "1 Eintrag" : `${n} Einträge`);
const send = (body) => call("POST", "/api/entries/import", { ...body, group: get("add-group")?.value });

/** Baut die Auswahl, welche Spalte der Datei wohin gehört. */
function showColumns() {
  const first = table.rows[0].cells;
  const width = Math.max(...table.rows.map(({ cells }) => cells.length));
  const names = Array.from({ length: width }, (_, i) => (header.checked && first[i]) || `Spalte ${i + 1}`);
  const places = guessColumns(header.checked ? names : [], columns);
  get("table-columns").replaceChildren(
    ...columns.map(({ field, label, required }) => {
      const none = required ? [] : [element("option", { value: "-1" }, "nicht übernehmen")];
      const choice = element("select", { "data-field": field, onchange: check }, ...none, ...names.map((name, i) => element("option", { value: i }, name)));
      choice.value = places[field];
      return element("label", { class: "field" }, `${label} steht in`, choice);
    }),
  );
}

/** Zeigt, was ankommt, und lässt den Server jede Zeile prüfen. Geändert wird dabei nichts. */
async function check() {
  const now = ++turn;
  take.disabled = true;
  get("table-message").textContent = "";
  const choices = [...get("table-columns").querySelectorAll("select")];
  const places = Object.fromEntries(choices.map((choice) => [choice.dataset.field, Number(choice.value)]));
  const used = columns.filter(({ field }) => places[field] >= 0);
  const read = toEntries(header.checked ? table.rows.slice(1) : table.rows, columns, places, table.decimal);
  const wanted = onlyNew(read.entries, listed(), used.map(({ field }) => field));
  let problems = read.problems;
  try {
    // Was schon hier nicht lesbar ist, hat seine Meldung.
    const broken = new Set(problems.map(({ row }) => row));
    const rows = wanted.filter(({ row }) => !broken.has(row));
    if (rows.length) problems = [...problems, ...(await send({ rows, check: true })).problems].sort((a, b) => a.row - b.row);
  } catch (error) {
    if (now !== turn) return;
    get("table-check").hidden = true;
    return fail(error);
  }
  if (now !== turn) return;
  fresh = wanted;
  const left = [...choices[0].options].filter(({ value }) => value >= 0 && !Object.values(places).includes(Number(value)));
  const known = read.entries.length - wanted.length;
  get("table-summary").textContent = [
    `${table.name}:`,
    problems.length ? "Noch nichts übernommen. Verbessere diese Zeilen in der Tabelle und wähle die Datei neu aus." : `${count(wanted.length)} zum Übernehmen.`,
    known ? `${count(known)} gibt es genau so schon, das bleibt weg.` : "",
    left.length ? `Nicht übernommene Spalten: ${left.map(({ text }) => text).join(", ")}.` : "",
  ].filter(Boolean).join(" ");
  const more = problems.length - SHOWN_PROBLEMS;
  get("table-problems").replaceChildren(
    ...problems.slice(0, SHOWN_PROBLEMS).map(({ row, message }) => element("li", {}, `Zeile ${row}: ${message}`)),
    ...(more > 0 ? [element("li", {}, `Dazu ${more} weitere Fehler.`)] : []),
  );
  get("table-preview").replaceChildren(...(wanted.length ? [preview(used, wanted)] : []));
  take.textContent = `${count(wanted.length)} übernehmen`;
  take.disabled = problems.length > 0 || !wanted.length;
  get("table-check").hidden = false;
}

function preview(used, entries) {
  const line = (tag, cells) => element("tr", {}, ...cells.map((text) => element(tag, {}, text)));
  return element(
    "table",
    {},
    element("caption", {}, entries.length > SHOWN ? `Die ersten ${SHOWN} Einträge` : "Vorschau"),
    element("thead", {}, line("th", used.map(({ label }) => label))),
    element("tbody", {}, ...entries.slice(0, SHOWN).map(({ entry }) => line("td", used.map(({ field, kind }) => show(entry[field], kind))))),
  );
}

file.addEventListener("change", async () => {
  const [chosen] = file.files;
  if (!chosen) return;
  const now = ++turn;
  get("table-check").hidden = true;
  for (const id of ["table-message", "table-done"]) get(id).textContent = "";
  try {
    if (chosen.size > MAX_FILE) throw new Error(TOO_BIG);
    const read = readTable(new Uint8Array(await chosen.arrayBuffer()));
    if (now !== turn) return;
    table = { ...read, name: chosen.name };
    // Eine einzelne Zeile ist kaum nur eine Überschrift.
    header.checked = table.rows.length > 1;
    showColumns();
    await check();
  } catch (error) {
    if (now === turn) fail(error);
  } finally {
    // Sonst merkt der Browser nicht, wenn dieselbe Datei verbessert noch einmal kommt.
    file.value = "";
  }
});
header.addEventListener("change", () => {
  showColumns();
  check();
});
get("table-cancel").addEventListener("click", closeTable);
get("table-check").addEventListener("submit", async (event) => {
  event.preventDefault();
  if (take.disabled) return;
  take.disabled = true;
  try {
    const { added } = await send({ rows: fresh });
    closeTable();
    get("table-done").textContent = `${count(added)} übernommen.`;
    await showEntries();
  } catch (error) {
    // Vielleicht kam nur die Antwort nicht an. Was schon da ist, fällt dann heraus.
    await showEntries().catch(() => {});
    if (table) await check();
    fail(error);
  }
});

get("table-save").addEventListener("click", () => {
  const entries = listed();
  get("table-done").textContent = entries.length ? "" : "Es gibt noch keine Einträge.";
  if (!entries.length) return;
  const address = URL.createObjectURL(new Blob([writeTable(entries, columns)], { type: "text/csv;charset=utf-8" }));
  const day = new Date().toLocaleDateString("sv");
  const link = element("a", { href: address, download: `${document.title.replaceAll(/[\\/:*?"<>|]/g, " ")} ${day}.csv` });
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(address), 60_000);
});
