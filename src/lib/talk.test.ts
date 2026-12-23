import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Entry } from "#lib/history";
import { merge, refreshFrom, rows, Talk, type Page } from "#lib/talk.svelte";
import type { SessionSummary } from "#lib/companion";

const text = (n: number): Entry => ({ type: "text", text: String(n) });
const span = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => text(from + i));
const page = (first: number, total: number, entries: Entry[], more: Partial<Page> = {}): Page => ({
  id: "a",
  title: "Titel",
  project: "Projekt",
  agent: "Claude Code",
  status: "running",
  session: 7,
  can_follow: true,
  waiting: [],
  first,
  total,
  entries,
  shifting: false,
  ...more,
});
const shown = (p: Page) => p.entries.map((e) => (e.type === "text" ? e.text : e.type));

describe("Stücke zusammensetzen", () => {
  it("hängt Neues an und ersetzt, was sich geändert hat", () => {
    const seen = page(5, 10, span(5, 10));
    const merged = merge(seen, page(8, 12, [text(80), text(90), text(10), text(11)]));
    expect(merged.first).toBe(5);
    expect(shown(merged)).toEqual(["5", "6", "7", "80", "90", "10", "11"]);
  });

  it("setzt Früheres davor und behält den Rest", () => {
    const merged = merge(page(5, 7, span(5, 7)), page(0, 7, span(0, 5)));
    expect(merged.first).toBe(0);
    expect(shown(merged)).toEqual(["0", "1", "2", "3", "4", "5", "6"]);
  });

  it("vergisst Einträge, die es nicht mehr gibt", () => {
    const merged = merge(page(0, 6, span(0, 6)), page(2, 4, [text(2), text(3)]));
    expect(shown(merged)).toEqual(["0", "1", "2", "3"]);
  });

  it("fängt bei Lücken, verschobenen Nummern oder einer anderen Sitzung neu an", () => {
    const seen = page(0, 5, span(0, 5));
    expect(merge(seen, page(9, 11, span(9, 11))).first).toBe(9);
    expect(merge(seen, page(3, 1500, span(3, 9), { shifting: true })).first).toBe(3);
    expect(merge(seen, page(4, 5, span(4, 5), { id: "b" })).first).toBe(4);
  });

  it("frischt ab der ältesten Stelle auf, die sich noch ändern kann", () => {
    const tool: Entry = { type: "tool", name: "Bash", detail: "", failed: false };
    const ask = (answered: string | null): Entry => ({
      type: "request",
      event: { kind: "approval", request_id: "r", tool: "Bash", detail: "", always: null } as never,
      answered,
    });
    expect(refreshFrom(page(10, 20, span(10, 20)))).toBe(17);
    expect(refreshFrom(page(10, 21, [...span(10, 12), tool, ...span(13, 21)]))).toBe(12);
    expect(refreshFrom(page(10, 21, [ask(null), tool, ...span(12, 21)]))).toBe(10);
    expect(refreshFrom(page(10, 21, [ask("Ja"), tool, ...span(12, 21)]))).toBe(11);
    expect(refreshFrom(page(10, 1500, span(10, 20), { shifting: true }))).toBeNull();
  });
});

describe("Liste der Sitzungen", () => {
  it("zeigt jede Unterhaltung nur einmal, mit ihrem neuesten Auftrag", () => {
    const s = (id: number, conversation: string | null): SessionSummary =>
      ({ id, task: String(id), running: false, flow: false, open: [], conversation }) as SessionSummary;
    const list = [s(5, "a"), s(4, null), s(3, "a"), s(2, "b"), s(1, null)];
    expect(rows(list).map((r) => r.id)).toEqual([5, 4, 2, 1]);
  });
});

describe("Unterhaltung am Handy", () => {
  const ask = vi.fn();
  beforeEach(() => {
    vi.useFakeTimers();
    ask.mockReset();
  });
  afterEach(() => vi.useRealTimers());

  it("lädt das Ende, dann nur noch, was neu ist, und bündelt Anstöße", async () => {
    ask.mockResolvedValueOnce(page(40, 100, span(40, 100)));
    const talk = new Talk(ask);
    await talk.open("a");
    expect(ask).toHaveBeenLastCalledWith({ what: "conversation", id: "a" });

    ask.mockResolvedValueOnce(page(97, 101, span(97, 101)));
    talk.touch();
    talk.touch();
    talk.touch();
    await vi.runAllTimersAsync();
    expect(ask).toHaveBeenCalledTimes(2);
    expect(ask).toHaveBeenLastCalledWith({ what: "conversation", id: "a", from: 97 });
    expect(talk.view?.entries).toHaveLength(61);

    ask.mockResolvedValueOnce(page(0, 101, span(0, 40)));
    await talk.earlier();
    expect(ask).toHaveBeenLastCalledWith({ what: "conversation", id: "a", before: 40 });
    expect(talk.view?.first).toBe(0);
  });

  it("holt nach, was während einer Anfrage geschah", async () => {
    ask.mockResolvedValueOnce(page(0, 5, span(0, 5)));
    const talk = new Talk(ask);
    await talk.open("a");
    let answer!: (p: Page) => void;
    ask.mockReturnValueOnce(new Promise<Page>((done) => (answer = done)));
    talk.touch();
    await vi.advanceTimersByTimeAsync(1_000);
    talk.touch();
    ask.mockResolvedValueOnce(page(3, 7, span(3, 7)));
    answer(page(2, 6, span(2, 6)));
    await vi.runAllTimersAsync();
    expect(ask).toHaveBeenCalledTimes(3);
    expect(talk.view?.total).toBe(7);
  });

  it("übergeht Antworten zu einer Unterhaltung, die nicht mehr offen ist", async () => {
    let late!: (p: Page) => void;
    ask.mockReturnValueOnce(new Promise<Page>((done) => (late = done)));
    const talk = new Talk(ask);
    const first = talk.open("a");
    ask.mockResolvedValueOnce(page(0, 1, span(0, 1), { id: "b" }));
    await talk.open("b");
    late(page(0, 9, span(0, 9)));
    await first;
    expect(talk.view?.id).toBe("b");
    expect(talk.view?.total).toBe(1);
  });

  it("schickt eine Nachricht und behält den Text, wenn sie nicht ankommt", async () => {
    ask.mockResolvedValue(page(0, 1, span(0, 1)));
    const talk = new Talk(ask);
    await talk.open("a");
    talk.draft = "  Mach den Knopf grün ";
    ask.mockRejectedValueOnce(new Error("Nicht verbunden."));
    await talk.send();
    expect(talk.error).toBe("Nicht verbunden.");
    expect(talk.draft).toBe("  Mach den Knopf grün ");

    await talk.send();
    expect(ask).toHaveBeenCalledWith({ what: "follow-up", conversation: "a", text: "Mach den Knopf grün" });
    expect(talk.draft).toBe("");
    expect(talk.error).toBeNull();

    await talk.withdraw("q1");
    expect(ask).toHaveBeenCalledWith({ what: "withdraw", conversation: "a", message: "q1" });
    await talk.sendWaiting();
    expect(ask).toHaveBeenCalledWith({ what: "send-waiting", conversation: "a" });
    expect(ask).toHaveBeenLastCalledWith({ what: "conversation", id: "a", from: 0 });
  });

  it("verliert nichts, was während des Sendens geschrieben wird", async () => {
    ask.mockResolvedValue(page(0, 1, span(0, 1)));
    const talk = new Talk(ask);
    await talk.open("a");
    let refuse!: (err: Error) => void;
    ask.mockReturnValueOnce(new Promise((_, fail) => (refuse = fail)));
    talk.draft = "eins";
    const sending = talk.send();
    expect(talk.draft).toBe("");
    talk.draft = "zwei";
    refuse(new Error("weg"));
    await sending;
    expect(talk.draft).toBe("eins\n\nzwei");
  });

  it("behält den Entwurf je Unterhaltung für sich", async () => {
    ask.mockImplementation(async (q: { id: string }) => page(0, 1, span(0, 1), { id: q.id }));
    const talk = new Talk(ask);
    await talk.open("a");
    talk.draft = "für a";
    await talk.open("b");
    expect(talk.draft).toBe("");
    await talk.open("a");
    expect(talk.draft).toBe("für a");
  });
});
