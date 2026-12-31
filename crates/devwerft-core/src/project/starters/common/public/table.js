// Liest und schreibt Tabellen als CSV, so wie Excel sie speichert. Hier steht nur Rechnen, die
// Seite dazu ist `transfer.js`. Welche Spalten es gibt, steht in `columns.js`.

/** Damit würde Excel eine Zelle als Formel ausführen. */
const FORMULA = /^'*[=+\-@\t\r\n＝＋－＠]/;
const YES = new Set(["ja", "j", "x", "✓", "wahr", "true", "yes", "1"]);
const NO = new Set(["", "nein", "n", "falsch", "false", "no", "0"]);

/** `rows` sind die Zeilen mit Inhalt, `row` ihre Nummer in Excel. Wirft einen Fehler zum Anzeigen. */
export function readTable(bytes) {
  const [text, sep] = takeSeparator(decode(bytes));
  const rows = split(text, sep)
    .map((cells, i) => ({ row: i + 1, cells: cells.map(soften) }))
    .filter(({ cells }) => cells.some(Boolean));
  if (!rows.length) throw new Error("In der Tabelle steht nichts.");
  // Trennt ein Komma die Spalten, stehen Zahlen mit Punkt darin.
  return { rows, decimal: sep === "," ? "." : "," };
}

function decode(bytes) {
  const starts = (...wanted) => wanted.every((byte, i) => bytes[i] === byte);
  if (starts(0x50, 0x4b) || starts(0xd0, 0xcf, 0x11, 0xe0)) {
    throw new Error("Das ist eine Excel-Datei. Wähle in Excel „Speichern unter“, dann „CSV UTF-8“, und nimm die neue Datei.");
  }
  let text;
  if (starts(0xff, 0xfe)) text = new TextDecoder("utf-16le").decode(bytes);
  else if (starts(0xfe, 0xff)) text = new TextDecoder("utf-16be").decode(bytes);
  else {
    try {
      text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
      // Das einfache „CSV“ aus Excel unter Windows.
      text = new TextDecoder("windows-1252").decode(bytes);
    }
  }
  if (text.includes("\0")) throw new Error("Diese Datei ist keine Tabelle. Gebraucht wird eine CSV-Datei.");
  return text;
}

/** Excel trennt je nach Land mit Semikolon, Komma oder Tabulator. Die erste Zeile verrät es. */
function takeSeparator(text) {
  const told = /^sep=(.)(\r\n|\r|\n|$)/i.exec(text);
  if (told) return [text.slice(told[0].length), told[1]];
  const first = text.trimStart().replaceAll(/"[^"]*"/g, "").split(/[\r\n]/, 1)[0];
  return [text, ["\t", ";", ","].find((sep) => first.includes(sep)) ?? ";"];
}

function split(text, sep) {
  const rows = [[]];
  let cell = "";
  let quoted = 0;
  const endCell = () => {
    rows.at(-1).push(cell);
    cell = "";
  };
  for (let i = 0; i < text.length; i++) {
    const char = text[i];
    if (quoted) {
      if (char !== '"') cell += char;
      else if (text[i + 1] === '"') cell += text[++i];
      else quoted = 0;
    } else if (char === '"' && !cell) quoted = rows.length;
    else if (char === sep) endCell();
    else if (char === "\n" || char === "\r") {
      if (char === "\r" && text[i + 1] === "\n") i++;
      endCell();
      rows.push([]);
    } else cell += char;
  }
  if (quoted) throw new Error(`In Zeile ${quoted} beginnt ein Anführungszeichen, das nirgends endet.`);
  endCell();
  return rows;
}

/** Nimmt weg, was `writeTable` zum Entschärfen davorsetzt. */
function soften(cell) {
  const text = cell.trim();
  return text.startsWith("'") && FORMULA.test(text) ? text.slice(1) : text;
}

/** Welche Spalte der Datei zu welchem Feld gehört, -1 für keine. Notfalls füllt die erste freie ein Pflichtfeld. */
export function guessColumns(header, columns) {
  const plain = (text) => text.toLowerCase().replaceAll(/[^\p{L}\p{N}]/gu, "");
  const names = header.map(plain);
  const found = {};
  for (const { field, label, also = [] } of columns) {
    const at = [label, field, ...also].map((name) => names.indexOf(plain(name))).find((i) => i >= 0) ?? -1;
    found[field] = Object.values(found).includes(at) ? -1 : at;
  }
  for (const { field, required } of columns) {
    if (required && found[field] < 0) found[field] = Math.max(0, names.findIndex((_, i) => !Object.values(found).includes(i)));
  }
  return found;
}

/** Macht aus Zeilen Einträge. Was sich nicht lesen lässt, steht mit seiner Zeile in `problems`. */
export function toEntries(rows, columns, places, decimal) {
  const entries = [];
  const problems = [];
  for (const { row, cells } of rows) {
    const entry = {};
    for (const { field, label, kind = "text" } of columns) {
      if (places[field] < 0) continue;
      const text = cells[places[field]] ?? "";
      const value = READ[kind](text, decimal);
      if (value === undefined) problems.push({ row, message: `„${text}“ in „${label}“ ist ${WANTED[kind]}.` });
      entry[field] = value;
    }
    entries.push({ row, entry });
  }
  return { entries, problems };
}

const WANTED = {
  number: "keine Zahl",
  date: "kein Datum. Gebraucht wird es wie 31.12.2026",
  yesNo: "weder „ja“ noch „nein“",
};

/** `undefined` heißt unlesbar, `null` leer. */
const READ = {
  text: (text) => text,
  number: (text, decimal) => (text ? readNumber(text, decimal) : null),
  date: (text) => (text ? readDate(text) : null),
  yesNo(text) {
    const word = text.toLowerCase();
    return YES.has(word) ? true : NO.has(word) ? false : undefined;
  },
};

function readNumber(text, decimal) {
  const clean = text.replace(/^€|(€|EUR)$/i, "").replaceAll(/[\s'’]/g, "").replace("−", "-");
  const parts = /^([+-]?)(\d[\d.,]*)$/.exec(clean);
  if (!parts) return undefined;
  const [, sign, digits] = parts;
  const last = digits.search(/[.,]\d*$/);
  let point = last < 0 ? "" : digits[last];
  // „1.234“ kann beides heißen, dann zählt, wie die Datei sonst Zahlen schreibt.
  const both = digits.includes(".") && digits.includes(",");
  const unclear = !both && /^[1-9]\d{0,2}[.,]\d{3}$/.test(digits);
  const repeated = point && digits.indexOf(point) !== last;
  if (repeated || (unclear && point !== decimal)) point = "";
  const whole = point ? digits.slice(0, last) : digits;
  if (!/^(\d+|\d{1,3}(\.\d{3})+|\d{1,3}(,\d{3})+)$/.test(whole)) return undefined;
  return Number(`${sign}${whole.replaceAll(/[.,]/g, "")}.${point ? digits.slice(last + 1) : ""}0`);
}

function readDate(text) {
  const day = text.replace(/[ T]\d{1,2}:\d{2}(:\d{2})?$/, "");
  const german = /^(\d{1,2})\.(\d{1,2})\.(\d{4}|\d{2})$/.exec(day);
  const iso = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (!german && !iso) return undefined;
  let [y, m, d] = (german ? [german[3], german[2], german[1]] : iso.slice(1)).map(Number);
  // Wie Excel: 29 ist 2029, 30 ist 1930.
  if (german?.[3].length === 2) y += y < 30 ? 2000 : 1900;
  const result = `${String(y).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
  const date = new Date(`${result}T00:00:00Z`);
  return !Number.isNaN(date.getTime()) && date.toISOString().startsWith(result) ? result : undefined;
}

/** Lässt weg, was in allen eingelesenen Feldern genau so schon da ist. */
export function onlyNew(entries, existing, fields) {
  const key = (entry) => JSON.stringify(fields.map((field) => entry[field] ?? ""));
  const known = new Set(existing.map(key));
  return entries.filter(({ entry }) => !known.has(key(entry)));
}

/** So, wie ein Mensch den Wert in der Tabelle liest. */
export function show(value, kind = "text") {
  if (value === undefined || value === null) return "";
  if (kind === "yesNo") return value ? "ja" : "nein";
  if (kind === "number") return String(value).replace(".", ",");
  if (kind === "date") return value.split("-").reverse().join(".");
  return String(value);
}

/** Eine CSV-Datei, die deutsches Excel mit Doppelklick richtig öffnet. */
export function writeTable(entries, columns) {
  const cell = (text) => (/[";\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text);
  // Was mit = beginnt, könnte in Excel etwas ausführen. Mit ' davor bleibt es Text.
  const safe = (text, kind) => (kind !== "number" && FORMULA.test(text) ? `'${text}` : text);
  const lines = [
    columns.map(({ label }) => label),
    ...entries.map((entry) => columns.map(({ field, kind }) => safe(show(entry[field], kind), kind))),
  ];
  // Am unsichtbaren Zeichen vorn erkennt Excel die Umlaute.
  return `\ufeff${lines.map((line) => line.map(cell).join(";")).join("\r\n")}\r\n`;
}
