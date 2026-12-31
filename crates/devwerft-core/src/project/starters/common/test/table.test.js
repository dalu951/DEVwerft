// Tabellen, wie Excel sie wirklich schreibt, und zurück.
import assert from "node:assert/strict";
import test from "node:test";
import { columns as own } from "../public/columns.js";
import { guessColumns, onlyNew, readTable, show, toEntries, writeTable } from "../public/table.js";

const columns = [
  { field: "name", label: "Name", required: true },
  { field: "fee", label: "Beitrag", kind: "number", also: ["Betrag"] },
  { field: "since", label: "Eintritt", kind: "date" },
  { field: "paid", label: "Bezahlt", kind: "yesNo" },
];
const utf8 = (text) => new TextEncoder().encode(text);
/** So speichert Excel unter Windows das einfache „CSV“. */
const ansi = (text) => Uint8Array.from(text, (char) => (char === "€" ? 0x80 : char.charCodeAt(0)));
const utf16 = (text) => new Uint8Array([0xff, 0xfe, ...Buffer.from(text, "utf16le")]);

function load(bytes) {
  const { rows, decimal } = readTable(bytes);
  const places = guessColumns(rows[0].cells, columns);
  return toEntries(rows.slice(1), columns, places, decimal);
}

test("Dateien aus deutschem Excel kommen richtig an", () => {
  const text = 'Name;Eintritt;Betrag;Bezahlt\r\nJörg Müßig;31.12.2026;1.234,50 €;ja\r\n"Weiß; Änne";1.2.99;-0,5;\r\n';
  for (const bytes of [ansi(text), utf8(text), utf8(`\ufeff${text}`), utf16(text.replaceAll(";", "\t").replace("Weiß\t", "Weiß;")), utf8(`sep=;\r\n${text}`)]) {
    assert.deepEqual(load(bytes), {
      problems: [],
      entries: [
        { row: 2, entry: { name: "Jörg Müßig", fee: 1234.5, since: "2026-12-31", paid: true } },
        { row: 3, entry: { name: "Weiß; Änne", fee: -0.5, since: "1999-02-01", paid: false } },
      ],
    });
  }
});

test("auch mit Komma getrennt, dann mit Punkt in den Zahlen", () => {
  const { entries } = load(utf8('Name,Betrag\nAnna,"1,234.50"\nBert,1.234\nClara,"2,5"'));
  assert.deepEqual(entries.map(({ entry }) => entry.fee), [1234.5, 1.234, 2.5]);
});

test("Zahlen werden nie falsch geraten", () => {
  const read = (text, decimal = ",") => toEntries([{ row: 1, cells: ["x", text] }], columns, { name: 0, fee: 1, since: -1, paid: -1 }, decimal);
  for (const [text, wanted] of [["1.234", 1234], ["1,234", 1.234], ["0.500", 0.5], ["12.50", 12.5], ["1.234.567", 1234567], ["1'234,5", 1234.5], ["−3", -3], ["", null]]) {
    assert.equal(read(text).entries[0].entry.fee, wanted, text);
  }
  assert.equal(read("1,234", ".").entries[0].entry.fee, 1234);
  for (const text of ["abc", "12a", "1.2.3", "1,23E+12", "1.23,456.7", "-", "="]) {
    assert.equal(read(text).problems.length, 1, text);
  }
});

test("Unlesbares wird mit seiner Zeile in Excel gemeldet", () => {
  const { problems } = load(utf8('Name;Eintritt;Betrag;Bezahlt\n"Zwei\nZeilen";;;\n;;;\n\nAnna;31.02.2026;viel;vielleicht\n'));
  assert.deepEqual(problems.map(({ row }) => row), [5, 5, 5]);
  assert.match(problems[0].message, /„viel“ in „Beitrag“ ist keine Zahl/);
  assert.match(load(utf8("Name;Eintritt\nx;12/31/2026")).problems[0].message, /kein Datum/);
});

test("falsche Dateien bekommen eine verständliche Meldung", () => {
  assert.throws(() => readTable(new Uint8Array([0x50, 0x4b, 3, 4])), /Excel-Datei/);
  assert.throws(() => readTable(new Uint8Array([1, 0, 2, 0])), /keine Tabelle/);
  assert.throws(() => readTable(utf8("")), /steht nichts/);
  assert.throws(() => readTable(utf8(";;\n;;")), /steht nichts/);
  assert.throws(() => readTable(utf8('a;b\n"offen;c\nd;e')), /In Zeile 2 .*Anführungszeichen/);
});

test("Spalten finden sich an der Überschrift, ein Pflichtfeld notfalls an der ersten freien", () => {
  assert.deepEqual(guessColumns(["betrag", "NAME "], columns), { name: 1, fee: 0, since: -1, paid: -1 });
  assert.deepEqual(guessColumns(["Beitrag", "Mitglied"], columns), { name: 1, fee: 0, since: -1, paid: -1 });
  assert.equal(guessColumns([], columns).name, 0);
});

test("Formeln sind beim Speichern entschärft und kommen unverändert zurück", () => {
  const names = ["=1+1", "+49 170 1", "-x", "@SUM(A1)", "'=schon", "'n Abend", 'Sie sagt "ja"; er\nnicht'];
  const entries = names.map((name) => ({ name, fee: -1.5, since: "2026-01-02", paid: true }));
  const text = writeTable(entries, columns);
  assert.ok(text.startsWith("\ufeffName;Beitrag;Eintritt;Bezahlt\r\n'=1+1;-1,5;02.01.2026;ja\r\n"), text);
  for (const line of text.split("\r\n").slice(1)) assert.doesNotMatch(line, /^"?[=+\-@]/);
  assert.deepEqual(load(utf8(text)).entries.map(({ entry }) => entry), entries);
  assert.equal(show(null, "number"), "");
});

test("was genau so schon da ist, kommt nicht doppelt", () => {
  const rows = [{ row: 2, entry: { title: "a", note: "" } }, { row: 3, entry: { title: "b", note: "" } }];
  assert.deepEqual(onlyNew(rows, [{ id: "1", title: "a", note: null }], ["title", "note"]), [rows[1]]);
});

test("die eigenen Spalten passen zu dem, was die Tabelle lesen kann", () => {
  const [row] = toEntries([{ row: 1, cells: own.map(() => "") }], own, Object.fromEntries(own.map(({ field }, i) => [field, i])), ",").entries;
  assert.deepEqual(Object.keys(row.entry), own.map(({ field }) => field));
  assert.ok(own.some(({ required }) => required));
});
