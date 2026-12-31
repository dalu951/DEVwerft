import { afterEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { when } from "./history";
import { i18n } from "./i18n/index.svelte";
import { eventText, guardApi, testText, type GuardEvent, type MailTest } from "./serverGuard";

const AT = Date.UTC(2027, 0, 15, 12) / 1000;
const event = (over: Partial<GuardEvent> = {}): GuardEvent => ({ kind: "crash", at: AT, until: AT + 125, restarted: null, mail: "sent", ...over });

afterEach(() => i18n.set("de"));

describe("Wächter auf dem Server", () => {
  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    i18n.set("de");
    await guardApi.set("/p", " ich@example.de ");
    await guardApi.set("/p", " ");
    await guardApi.off("/p");
    await guardApi.read("/p");
    await guardApi.test("/p");
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    expect(invoke.mock.calls).toEqual([
      ["guard_set", { project: "/p", to: "ich@example.de", language: "de", zone }],
      ["guard_set", { project: "/p", to: null, language: "de", zone }],
      ["guard_off", { project: "/p" }],
      ["guard_read", { project: "/p" }],
      ["guard_test", { project: "/p" }],
    ]);
  });

  it("erzählt, was geschah", () => {
    i18n.set("de");
    expect(eventText(event())).toBe(`Abgestürzt: ${when(AT)}, nach 2 Minuten vorbei, E-Mail verschickt`);
    expect(eventText(event({ kind: "silent", until: null, restarted: AT + 60, mail: null }))).toBe(
      `Antwortete nicht: ${when(AT)}, dauert an, vom Wächter neu gestartet`,
    );
    expect(eventText(event({ kind: "gap", until: AT + 10, mail: "off" }))).toBe(
      `Niemand passte auf, meist war der Server aus: ${when(AT)}, nach 1 Minute vorbei`,
    );
  });

  it("hat für jedes Ergebnis einen Satz in beiden Sprachen", () => {
    const results: MailTest["result"][] = ["sent", "no-mailbox", "no-product", "access", "later", "never", "unclear"];
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      for (const result of results) expect(testText({ result })).not.toContain("uptime.");
    }
    expect(testText({ result: "access", code: 535 })).toMatch(/535\.$/);
  });
});
