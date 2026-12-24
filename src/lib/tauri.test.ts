import { afterEach, describe, expect, it, vi } from "vitest";

const call = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => call(...args) }));

import { i18n } from "#lib/i18n/index.svelte";
import { invoke } from "./tauri";

describe("invoke", () => {
  afterEach(() => i18n.set("de"));

  it("reicht Aufruf und Ergebnis unverändert durch", async () => {
    call.mockResolvedValueOnce("Der Kommentar ist leer");
    i18n.set("en");
    expect(await invoke("files_read", { file: "a" })).toBe("Der Kommentar ist leer");
    expect(call).toHaveBeenLastCalledWith("files_read", { file: "a" });
  });

  it("übersetzt die Meldung eines gescheiterten Befehls", async () => {
    i18n.set("en");
    call.mockRejectedValueOnce("Branch nicht gefunden: main");
    await expect(invoke("git_switch")).rejects.toBe("Branch not found: main");
  });

  it("lässt andere Fehler, wie sie sind", async () => {
    i18n.set("en");
    const failure = { reason: "start", message: "Das Produkt hat keine Seite." };
    call.mockRejectedValueOnce(failure);
    await expect(invoke("preview_open")).rejects.toBe(failure);
  });
});
