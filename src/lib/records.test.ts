import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { i18n } from "#lib/i18n/index.svelte";
import { attachedText, changes, fixed, isLong, nameOf, options, rangeText, recordsApi, show, titleOf, toInput, visible, type Cell, type Column, type Table } from "./records";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("#lib/tauri", () => ({ invoke }));

const column = (name: string, kind: Column["kind"], more: Partial<Column> = {}): Column => ({ name, kind, choices: [], required: false, editable: true, ...more });
const cell = (text: string | null, more: Partial<Cell> = {}): Cell => ({ text, bytes: null, cut: false, label: null, ...more });

const table: Table = {
  name: "entries",
  entries: 1,
  hidden: 0,
  editable: true,
  columns: [
    column("id", "key", { editable: false }),
    column("group_id", "link", { editable: false }),
    column("title", "text", { required: true }),
    column("price", "number"),
    column("done", "flag", { required: true }),
    column("size", "choice", { choices: ["klein", "groß"] }),
    column("note", "text"),
  ],
};
const entry = {
  id: "1",
  seal: "s",
  cells: [cell("e1"), cell("g", { label: "Familie" }), cell("Äpfel"), cell("1.5"), cell("0"), cell(null), cell(null)],
};
const draft = () => Object.fromEntries(table.columns.map((c, at) => [c.name, toInput(c, entry.cells[at])]));

beforeEach(() => i18n.set("de"));
afterEach(() => i18n.set("de"));

describe("Einträge", () => {
  it("nennt Tabellen und Spalten verständlich", () => {
    expect(["entries", "due_date", "dueDate", "list_id", "shopping_items", "_x_"].map(nameOf)).toEqual(["Einträge", "Fällig am", "Fällig am", "Liste", "Shopping items", "X"]);
    i18n.set("en");
    expect(nameOf("due_date")).toBe("Due date");
  });

  it("zeigt Werte, wie ein Mensch sie schreibt", () => {
    const [, link, , price, done] = table.columns;
    expect(show(link, entry.cells[1])).toBe("Familie");
    expect(show(price, cell("1.5"))).toBe("1,5");
    expect([cell("1"), cell("0"), cell("true"), cell(null)].map((c) => show(done, c))).toEqual(["Ja", "Nein", "true", "–"]);
    expect(show(column("picture", "text"), cell(null, { bytes: 2048 }))).toMatch(/^Datei \(2/);
    expect(show(column("due", "text"), cell("2026-12-31"))).toBe("31.12.2026");
    expect(show(column("created_at", "text"), cell("2026-12-31T10:00:00.000Z"))).toMatch(/12\.26/);
    expect(show(column("created_at", "number"), cell("1798711200000"))).toMatch(/12\.26/);
    expect(show(column("amount", "number"), cell("1798711200000"))).toBe("1798711200000");
    expect(show(column("due", "text"), cell("2026-99-99"))).toBe("2026-99-99");
    expect(show(column("title", "text"), cell("lang", { cut: true }))).toBe("lang …");
    i18n.set("en");
    expect(show(price, cell("1.5"))).toBe("1.5");
  });

  it("schickt nur, was sich geändert hat", () => {
    expect(changes(table, entry, draft())).toEqual({});
    expect(changes(table, entry, { ...draft(), title: "Birnen", price: "2,25", done: "1", size: "groß" })).toEqual({ title: "Birnen", price: "2.25", done: "1", size: "groß" });
    expect(changes(table, entry, { ...draft(), title: "", price: "" })).toEqual({ title: "", price: null });
    expect(changes(table, entry, { ...draft(), id: "x", group_id: "y" })).toEqual({});
  });

  it("bietet erlaubte Werte an und verliert den jetzigen nicht", () => {
    expect(options(table.columns[4], cell("0")).map((o) => o.text)).toEqual(["Ja", "Nein"]);
    expect(options(table.columns[5], cell("alt")).map((o) => o.value)).toEqual(["", "klein", "groß", "alt"]);
  });

  it("lässt Dateien und sehr lange Texte in Ruhe", () => {
    const title = table.columns[2];
    expect([cell("x"), cell("x", { cut: true }), cell(null, { bytes: 1 })].map((c) => fixed(title, c))).toEqual([false, true, true]);
    expect(isLong(title, cell("kurz")) || !isLong(table.columns[6], cell(null)) || !isLong(title, cell("a\nb"))).toBe(false);
  });

  it("spricht Einträge mit ihrem Titel an", () => {
    expect(visible(table).map(({ at }) => at)).toEqual([1, 2, 3, 4, 5, 6]);
    expect(titleOf(table, entry.cells)).toBe("Äpfel");
    expect(titleOf(table, entry.cells.map((c, i) => (i === 2 ? cell("x".repeat(80)) : c)))).toHaveLength(60);
    expect(titleOf(table, entry.cells.map((c, i) => (i === 2 ? cell(" ") : c)))).toBe("Familie");
    expect(titleOf(table, entry.cells.map(() => cell(null)))).toBe("Eintrag");
  });

  it("zählt Seiten und Mitgelöschtes", () => {
    expect(rangeText(50, { total: 1234, lines: Array(50).fill({ id: null, cells: [] }) })).toBe("51 bis 100 von 1.234");
    expect(rangeText(0, { total: 0, lines: [] })).toBe("Keine Einträge");
    expect(attachedText({ entries: 2, plants: 1 })).toBe("Einträge (2), Pflanzen (1)");
  });

  it("ruft den Kern auf", async () => {
    invoke.mockResolvedValue(null);
    const target = { table: "entries", id: "1", seal: "s" };
    await recordsApi.tables("/p");
    await recordsApi.page("/p", { table: "entries", search: "", sort: null, descending: false, from: 0 });
    await recordsApi.entry("/p", "entries", "1");
    await recordsApi.attached("/p", target);
    await recordsApi.change("/p", target, { title: "a" });
    await recordsApi.remove("/p", target);
    expect(invoke.mock.calls.map((c) => c[0])).toEqual(["records_tables", "records_page", "records_entry", "records_attached", "records_change", "records_delete"]);
    expect(invoke.mock.calls[4][1]).toEqual({ project: "/p", target, values: { title: "a" } });
  });
});
