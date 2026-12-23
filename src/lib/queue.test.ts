import { describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

import { joinDrafts, queueApi, Turns } from "./queue.svelte";

describe("Turns", () => {
  it("bleibt zwischen zwei Aufträgen aus der Warteschlange in Arbeit", () => {
    const turns = new Turns();
    turns.start(1);
    turns.queue(true);
    expect(turns.finished()).toBe(false);
    expect([turns.running, turns.between]).toEqual([true, true]);
    turns.queue(true);
    turns.start(2);
    expect([turns.running, turns.between, turns.processId]).toEqual([true, false, 2]);
    turns.queue(false);
    expect(turns.running).toBe(true);
    expect(turns.finished()).toBe(true);
    expect([turns.running, turns.processId]).toEqual([false, null]);
  });

  it("endet, wenn vor dem nächsten Start alles zurückgezogen wurde", () => {
    const turns = new Turns();
    turns.start(1);
    turns.queue(true);
    turns.finished();
    expect(turns.queue(false)).toBe(true);
    expect(turns.running).toBe(false);
  });

  it("endet, wenn die nächste Nachricht nicht starten kann", () => {
    const turns = new Turns();
    turns.expect();
    turns.queue(true);
    turns.start(3);
    turns.queue(false);
    expect(turns.finished()).toBe(true);
  });

  it("vergisst nach dem Anhalten, was folgen sollte", () => {
    const turns = new Turns();
    turns.start(1);
    turns.queue(true);
    turns.stop();
    turns.start(2);
    expect(turns.finished()).toBe(true);
  });
});

describe("joinDrafts", () => {
  it("verliert nichts, was schon im Feld steht", () => {
    expect(joinDrafts("alt", "  ")).toBe("alt");
    expect(joinDrafts("alt", "neu")).toBe("alt\n\nneu");
  });
});

describe("queueApi", () => {
  it("nennt dem Backend Sitzung und Nachricht", async () => {
    invoke.mockResolvedValue(null);
    await queueApi.add("h", "Text", null);
    await queueApi.move("h", "m", 0);
    await queueApi.remove("h", "m");
    await queueApi.say("h", "m");
    expect(invoke.mock.calls).toEqual([
      ["session_queue_add", { historyId: "h", text: "Text", attachments: null }],
      ["session_queue_move", { historyId: "h", id: "m", to: 0 }],
      ["session_queue_remove", { historyId: "h", id: "m" }],
      ["session_queue_say", { historyId: "h", id: "m" }],
    ]);
  });
});
