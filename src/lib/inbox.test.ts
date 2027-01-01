import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { tIn, type MessageKey } from "#lib/i18n/index.svelte";
import messages from "#lib/i18n/messages/inbox";
import {
  blocks,
  inbox,
  inboxApi,
  kindLabel,
  paused,
  reasonLabel,
  sectionOf,
  seenBy,
  snoozeUntil,
  suggestAddress,
  type InboxItem,
  type InboxView,
  type InboxPlace,
  type InboxReason,
} from "./inbox.svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const item = (over: Partial<InboxItem> = {}): InboxItem => ({
  id: "done:s-1",
  kind: "done",
  reason: "finished",
  project: "/p",
  project_name: "Rezepte",
  subject: "Suche bauen",
  detail: "",
  at: 1,
  place: "session",
  record: "s-1",
  ask: null,
  ...over,
});
const view = (...open: InboxItem[]) => ({ open, later: [] });

beforeEach(() => {
  vi.mocked(invoke).mockReset().mockResolvedValue(view());
  vi.mocked(listen).mockReset();
  inbox.show(null);
  inbox.set(view());
  inbox.target = null;
});

describe("Posteingang", () => {
  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    await inboxApi.view();
    await inboxApi.snooze("a", null);
    await inboxApi.readWeek();
    await inboxApi.settings();
    await inboxApi.saveSettings({ desktop: true, week: true, repeats: true, push: false, address: "", token: null });
    await inboxApi.testPush();
    await inboxApi.language("en");
    await inboxApi.answer(7, "r1", { kind: "allow" });
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["inbox_view"],
      ["inbox_snooze", { id: "a", until: null }],
      ["inbox_week_read"],
      ["inbox_settings"],
      ["inbox_settings_save", { settings: { desktop: true, week: true, repeats: true, push: false, address: "", token: null } }],
      ["inbox_push_test"],
      ["inbox_language", { language: "en" }],
      ["session_answer", { id: 7, request: "r1", answer: { kind: "allow" } }],
    ]);
  });

  it("lässt nur abhaken, wo keine Arbeit stillsteht", () => {
    const kinds = ["question", "approval", "live", "ci", "review", "paused", "done"] as const;
    expect(kinds.filter((kind) => blocks(item({ kind })))).toEqual(["question", "approval"]);
    for (const kind of kinds) expect(kindLabel(kind)).not.toContain("inbox.");
  });

  it("erkennt Arbeit, die weitergehen kann", () => {
    const reasons = ["limit-reached", "cut-off", "unanswered", "finished", "failed"] as const;
    expect(reasons.filter((reason) => paused(item({ kind: "done", reason })))).toEqual([
      "limit-reached",
      "cut-off",
      "unanswered",
    ]);
  });

  it("hat für jeden Grund einen Satz", () => {
    const reasons = Object.keys(messages.de).filter((k) => k.startsWith("inbox.reason."));
    expect(reasons).toHaveLength(39);
    for (const key of reasons) {
      const label = reasonLabel(key.slice(13) as InboxReason);
      expect([tIn("de", key as MessageKey), tIn("en", key as MessageKey)]).toContain(label);
      expect(label).not.toBe(key);
    }
  });

  it("führt jeden Eintrag in den passenden Bereich", () => {
    const places: InboxPlace[] = ["session", "flow", "parallel", "product", "ci", "reviews", "trust", "budget", "models", "live", "automation", "upgrade", "health", "lead", "reports", "shield"];
    expect(places.map(sectionOf)).toEqual([
      "Sitzungen",
      "Sitzungen",
      "Sitzungen",
      "Mein Produkt",
      "Übersicht",
      "Repo-Pflege",
      "Übersicht",
      "Modelle",
      "Modelle",
      "Mein Produkt",
      "Automationen",
      "Repo-Pflege",
      "Repo-Pflege",
      "Projektleitung",
      "Mein Produkt",
      "Mein Produkt",
    ]);
  });

  it("schlummert eine Stunde oder bis morgen früh, auch über den Monatswechsel", () => {
    const now = new Date(2026, 11, 31, 22, 15, 30);
    expect(snoozeUntil("hour", now)).toBe(new Date(2026, 11, 31, 23, 15, 30).getTime() / 1000);
    expect(snoozeUntil("tomorrow", now)).toBe(new Date(2027, 0, 1, 8, 0, 0).getTime() / 1000);
  });

  it("schlägt jedes Mal ein anderes Thema ohne Hinweis auf die App vor", () => {
    const [a, b] = [suggestAddress(), suggestAddress()];
    expect(a).toMatch(/^https:\/\/ntfy\.sh\/[0-9a-f]{30}$/);
    expect(a).not.toBe(b);
  });

  it("erkennt nur genau das Gezeigte als gesehen", () => {
    const items = [
      item(),
      item({ id: "done:s-2", record: "s-2" }),
      item({ id: "done:q", project: "/q" }),
      item({ id: "ask", kind: "question" }),
      item({ id: "flow", place: "flow" }),
    ];
    expect(seenBy(items, null)).toEqual([]);
    expect(seenBy(items, { place: "session", project: "/p", record: "s-1" })).toEqual(["done:s-1"]);
  });

  it("hakt ab, was die Ansicht zeigt, auch wenn es erst später kommt", () => {
    inbox.show({ place: "session", project: "/p", record: "s-1" });
    expect(invoke).not.toHaveBeenCalled();
    inbox.set(view(item(), item({ id: "done:s-2", record: "s-2" })));
    expect(invoke).toHaveBeenCalledWith("inbox_dismiss", { ids: ["done:s-1"] });
    expect(inbox.open.map((i) => i.id)).toEqual(["done:s-2"]);
  });

  it("wartet ohne Fokus, bis wieder jemand hinsieht", () => {
    const hasFocus = vi.fn(() => false);
    vi.stubGlobal("document", { hasFocus });
    try {
      inbox.show({ place: "session", project: "/p", record: "s-1" });
      inbox.set(view(item()));
      expect(inbox.open).toHaveLength(1);
      hasFocus.mockReturnValue(true);
      inbox.set(view(item()));
      expect(inbox.open).toHaveLength(0);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("gibt das Ziel genau einmal und nur im passenden Projekt heraus", () => {
    const target = { place: "flow", project: "/p", record: "f-1" } as const;
    inbox.target = target;
    expect(inbox.take("/q", ["flow"])).toBeNull();
    expect(inbox.take("/p", ["session"])).toBeNull();
    expect(inbox.take("/p", ["flow"])).toEqual(target);
    expect(inbox.take("/p", ["flow"])).toBeNull();
  });

  it("übernimmt nach Abhaken und Schlummern den neuen Stand", async () => {
    inbox.set(view(item()));
    await inbox.dismiss(["done:s-1"]);
    expect(inbox.open).toEqual([]);
    vi.mocked(invoke).mockResolvedValue({ open: [], later: [{ ...item(), until: 9 }] });
    await inbox.snooze("done:s-1", 9);
    expect(inbox.later[0].until).toBe(9);
  });

  it("zeigt den Wochenüberblick, bis er gelesen ist", async () => {
    const usage = { runs: 0, cost_usd: 0, priced_runs: 0, input_tokens: 0, output_tokens: 0 };
    inbox.set({ ...view(), week: { span: { monday: "2026-12-21", from: 0, until: 1 }, projects: [], usage, unread: [] } });
    expect(inbox.week?.span.monday).toBe("2026-12-21");
    await inbox.readWeek();
    expect(invoke).toHaveBeenCalledWith("inbox_week_read");
    expect(inbox.week).toBeNull();
  });

  it("lädt, hört zu und hört auf", async () => {
    const stop = vi.fn();
    let send: (e: never) => void = () => {};
    vi.mocked(listen).mockImplementation(async (_, handler) => {
      send = handler as never;
      return stop;
    });
    vi.mocked(invoke).mockResolvedValue(view(item()));
    const end = inbox.start();
    await vi.waitFor(() => expect(inbox.open).toHaveLength(1));
    send({ payload: view() } as never);
    expect(inbox.open).toHaveLength(0);
    end();
    expect(stop).toHaveBeenCalledOnce();
  });

  it("lässt eine Meldung nicht von einer älteren Antwort überschreiben", async () => {
    let send: (e: never) => void = () => {};
    vi.mocked(listen).mockImplementation(async (_, handler) => {
      send = handler as never;
      return () => {};
    });
    let answer: (v: InboxView) => void = () => {};
    vi.mocked(invoke).mockReturnValue(new Promise((done) => (answer = done as typeof answer)));
    inbox.set(view());
    vi.mocked(invoke).mockClear();
    const end = inbox.start();
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith("inbox_view"));
    send({ payload: view(item()) } as never);
    answer(view());
    await new Promise((done) => setTimeout(done));
    expect(inbox.open).toHaveLength(1);
    end();
  });

  it("bleibt ohne Backend leer", async () => {
    vi.mocked(listen).mockRejectedValue(new Error("kein Tauri"));
    const end = inbox.start();
    await Promise.resolve();
    expect(inbox.open).toEqual([]);
    end();
  });
});
