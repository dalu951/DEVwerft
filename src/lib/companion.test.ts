import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
  Channel: class MockChannel<T> {
    onmessage: ((msg: T) => void) | null = null;
  },
}));

import { i18n } from "#lib/i18n/index.svelte";
import { consent } from "#lib/consent.svelte";
import { companion, deviceName, isMobile } from "./companion";

describe("companion API", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockResolvedValue(undefined);
    consent.answer(true);
  });

  it("schickt ohne Zustimmung nichts, was bei einer KI landet", async () => {
    consent.revoke();
    const ways = [
      () => companion.start("p1", "session", "Tests", null),
      () => companion.answer(1, "r", { kind: "allow" }),
      () => companion.ask({ what: "follow-up", conversation: "c", text: "Hallo" }),
      () => companion.ask({ what: "send-waiting", conversation: "c" }),
      () => companion.ask({ what: "resume", id: "c", text: "Mach weiter." }),
      () => companion.ask({ what: "product-step", project: "p1", step: { do: "wish", text: "Blau" } }),
      () => companion.ask({ what: "pin-note", project: "p1", pin: 1, text: "Blau" }),
      () => companion.ask({ what: "pin-go-on", project: "p1", pin: null }),
    ];
    for (const way of ways) {
      const refused = expect(way()).rejects.toThrow();
      expect(consent.asking).toBe(true);
      consent.answer(false);
      await refused;
    }
    expect(invoke).not.toHaveBeenCalled();
    // Anhalten, Zurückziehen und Lesen gehen immer.
    await companion.stop(1);
    void companion.ask({ what: "product-step", project: "p1", step: { do: "pause" } }).catch(() => {});
    void companion.ask({ what: "withdraw", conversation: "c", message: "m" }).catch(() => {});
    void companion.ask({ what: "history", project: "p1" }).catch(() => {});
    void companion.ask({ what: "pins", project: "p1" }).catch(() => {});
    void companion.ask({ what: "pin-stop", project: "p1", pin: null }).catch(() => {});
    expect(consent.asking).toBe(false);
    expect(invoke).toHaveBeenCalledTimes(6);
  });

  it("öffnet nur benannte Seiten", async () => {
    i18n.set("en");
    await companion.open("privacy");
    expect(invoke).toHaveBeenLastCalledWith("companion_open", { page: "privacy", locale: "en" });
  });

  it("leitet Befehle korrekt an Tauri weiter", async () => {
    await companion.info();
    expect(invoke).toHaveBeenLastCalledWith("companion_info");

    await companion.pair("DEVWERFT1:abc");
    expect(invoke).toHaveBeenLastCalledWith("companion_pair", {
      ticket: "DEVWERFT1:abc",
      device: deviceName(),
    });

    await companion.start("p1", "flow", "Tests ergänzen", "kimi");
    expect(invoke).toHaveBeenLastCalledWith("companion_start", {
      projectId: "p1",
      kind: "flow",
      task: "Tests ergänzen",
      harness: "kimi",
    });

    await companion.stop(42);
    expect(invoke).toHaveBeenLastCalledWith("companion_stop", { session: 42 });

    await companion.forget();
    expect(invoke).toHaveBeenLastCalledWith("companion_forget");
  });

  it("verbindet Channel-Callback bei companion.connect", async () => {
    const onUpdate = vi.fn();
    await companion.connect(onUpdate);
    const [cmd, args] = invoke.mock.calls[0] as [
      string,
      { updates: { onmessage: ((msg: unknown) => void) | null } },
    ];
    expect(cmd).toBe("companion_connect");
    args.updates.onmessage?.({ kind: "connected", desktop: "PC" });
    expect(onUpdate).toHaveBeenCalledWith({ kind: "connected", desktop: "PC" });
  });

  describe("Anfragen", () => {
    type Link = { updates: { onmessage: (msg: unknown) => void } };
    async function connected(onUpdate = vi.fn()) {
      await companion.connect(onUpdate);
      const link = (invoke.mock.calls.at(-1) as [string, Link])[1].updates;
      return { onUpdate, tell: (msg: unknown) => link.onmessage(msg) };
    }
    const sentId = () => (invoke.mock.calls.at(-1) as [string, { id: number }])[1].id;
    const reply = (id: number, data: unknown, error: string | null = null) => ({
      kind: "message",
      message: { type: "reply", id, data, error },
    });

    it("ordnet Antworten zu, auch in anderer Reihenfolge", async () => {
      const { onUpdate, tell } = await connected();
      const first = companion.ask({ what: "history", project: "p1" });
      const a = sentId();
      const second = companion.ask({ what: "history", project: "p2" });
      const b = sentId();
      tell(reply(b, "zwei"));
      tell(reply(a, "eins"));
      tell(reply(999, "verirrt"));
      expect(await Promise.all([first, second])).toEqual(["eins", "zwei"]);
      expect(onUpdate).not.toHaveBeenCalled();
    });

    // Die Meldungen selbst übersetzt der Kern-Katalog, hier zählt der Weg.
    beforeEach(() => i18n.set("de"));

    it("meldet Absagen, abgebrochene Verbindungen und Stille", async () => {
      vi.useFakeTimers();
      const { tell } = await connected();
      const refused = companion.ask({ what: "history", project: "p1" });
      tell(reply(sentId(), null, "Nicht freigegeben."));
      await expect(refused).rejects.toThrow("Nicht freigegeben.");

      const cut = companion.ask({ what: "history", project: "p1" });
      tell({ kind: "disconnected", reason: "" });
      await expect(cut).rejects.toThrow();

      const silent = expect(companion.ask({ what: "history", project: "p1" })).rejects.toThrow();
      await vi.advanceTimersByTimeAsync(31_000);
      await silent;
      vi.useRealTimers();

      invoke.mockRejectedValueOnce("Nicht verbunden.");
      await expect(companion.ask({ what: "history", project: "p1" })).rejects.toBe("Nicht verbunden.");
    });
  });

  it("erkennt Gerätenamen und Mobile-Status defensiv", () => {
    expect(typeof deviceName()).toBe("string");
    expect(typeof isMobile()).toBe("boolean");
  });
});
