import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RemotePins, type RemoteBoard } from "#lib/afarPins.svelte";
import type { Ask, Asker } from "#lib/talk.svelte";

const board = (state: "running" | "stuck" = "stuck", busy = false): RemoteBoard => ({
  said: null,
  threads: [{ id: 1, title: "Kalender", state, reason: null, again: null, commit: false, report: "", unread: 0, asks: state === "stuck" }],
  more: 0,
  busy,
  waits: {},
  at_work: {},
});

function phone(answer: (ask: Ask) => unknown) {
  const asked: Ask[] = [];
  const ask: Asker = async <T>(a: Ask) => {
    asked.push(a);
    return (await answer(a)) as T;
  };
  return { asked, pins: new RemotePins(ask) };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("Pins am Handy", () => {
  it("antwortet, hält an und macht weiter, einzeln und für alle", async () => {
    const { asked, pins } = phone((a) => board(a.what === "pins" ? "stuck" : "running"));
    await pins.open("p");
    expect(pins.view?.threads[0].asks).toBe(true);
    expect(await pins.note(1, "Montag")).toBe(true);
    expect(pins.view?.threads[0].state).toBe("running");
    await pins.stop(1);
    await pins.stop();
    await pins.goOn(1);
    await pins.goOn();
    expect(asked.slice(1)).toEqual([
      { what: "pin-note", project: "p", pin: 1, text: "Montag" },
      { what: "pin-stop", project: "p", pin: 1 },
      { what: "pin-stop", project: "p", pin: null },
      { what: "pin-go-on", project: "p", pin: 1 },
      { what: "pin-go-on", project: "p", pin: null },
    ]);
    await pins.open(null);
  });

  it("sieht öfter nach, solange ein Pin oder die Leitung arbeitet", async () => {
    let view = board("running");
    const { asked, pins } = phone(() => view);
    await pins.open("p");
    await vi.advanceTimersByTimeAsync(4_000);
    expect(asked).toHaveLength(2);
    view = board("stuck", true);
    await vi.advanceTimersByTimeAsync(8_000);
    expect(asked).toHaveLength(4);
    view = board();
    await vi.advanceTimersByTimeAsync(4_000);
    await vi.advanceTimersByTimeAsync(14_000);
    expect(asked).toHaveLength(5);
    await pins.open(null);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("zeigt neben dem Grund einer Ablehnung den neuen Stand", async () => {
    let stopped = false;
    const { pins } = phone((a) => {
      if (a.what !== "pin-go-on") return board(stopped ? "running" : "stuck");
      stopped = true;
      throw new Error("Hier ist nichts angehalten.");
    });
    await pins.open("p");
    expect(await pins.goOn(1)).toBe(false);
    expect(pins.error).toBe("Hier ist nichts angehalten.");
    expect(pins.view?.threads[0].state).toBe("running");
    await pins.open(null);
  });
});
