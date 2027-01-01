import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Report } from "#lib/diagnostics";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("#lib/tauri", () => ({ invoke }));

import { crashReport } from "#lib/crashReport.svelte";

const makeReport = (pending: boolean): Report => ({
  crash: {
    at: "2026-12-31T19:00:00Z",
    version: "0.1.4",
    kind: "panic",
    message: "Unerwarteter Fehler",
    place: "crates/devwerft-core/src/lib.rs:42",
  },
  pending,
  log: ["start"],
  version: "0.1.4",
  system: "linux",
  webview: "webkit2gtk",
});

describe("crashReport", () => {
  beforeEach(() => {
    invoke.mockReset();
    crashReport.report = null;
  });

  it("startet ohne offenen Bericht", () => {
    expect(crashReport.report).toBeNull();
  });

  it("zeigt beim Prüfen nur einen neuen Absturz", async () => {
    const pendingReport = makeReport(true);
    invoke.mockResolvedValueOnce(pendingReport);

    await crashReport.check();

    expect(invoke).toHaveBeenCalledWith("diagnostics_report");
    expect(crashReport.report).toEqual(pendingReport);
  });

  it("lässt den Bericht beim Prüfen leer, wenn nichts Neues vorliegt", async () => {
    invoke.mockResolvedValueOnce(makeReport(false));

    await crashReport.check();

    expect(invoke).toHaveBeenCalledWith("diagnostics_report");
    expect(crashReport.report).toBeNull();
  });

  it("überschreibt beim Prüfen keinen bereits offenen Bericht mit einem älteren", async () => {
    const existing = makeReport(false);
    crashReport.report = existing;
    invoke.mockResolvedValueOnce(makeReport(false));

    await crashReport.check();

    expect(crashReport.report).toEqual(existing);
  });

  it("verschluckt Fehler beim Prüfen still", async () => {
    invoke.mockRejectedValueOnce(new Error("Kern nicht erreichbar"));

    await expect(crashReport.check()).resolves.toBeUndefined();
    expect(crashReport.report).toBeNull();
  });

  it("zeigt über show auch bereits gesehene Berichte", async () => {
    const seenReport = makeReport(false);
    invoke.mockResolvedValueOnce(seenReport);

    await crashReport.show();

    expect(invoke).toHaveBeenCalledWith("diagnostics_report");
    expect(crashReport.report).toEqual(seenReport);
  });

  it("gibt Fehler aus show an den Aufrufer weiter", async () => {
    const failure = new Error("Bericht nicht lesbar");
    invoke.mockRejectedValueOnce(failure);

    await expect(crashReport.show()).rejects.toBe(failure);
    expect(crashReport.report).toBeNull();
  });

  it("schließt einen neuen Absturz sofort und meldet ihn als gesehen", async () => {
    let finishSeen!: () => void;
    invoke.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          finishSeen = resolve;
        }),
    );
    crashReport.report = makeReport(true);

    const closing = crashReport.close();

    // Die Oberfläche blendet den Dialog direkt aus, ohne auf das Backend zu warten.
    expect(crashReport.report).toBeNull();
    expect(invoke).toHaveBeenCalledWith("diagnostics_seen");

    finishSeen();
    await expect(closing).resolves.toBeUndefined();
  });

  it("bleibt geschlossen, auch wenn diagnostics_seen fehlschlägt", async () => {
    invoke.mockRejectedValueOnce(new Error("Schreibfehler"));
    crashReport.report = makeReport(true);

    await expect(crashReport.close()).resolves.toBeUndefined();
    expect(invoke).toHaveBeenCalledWith("diagnostics_seen");
    expect(crashReport.report).toBeNull();
  });

  it("meldet beim Schließen eines bereits gesehenen Berichts nichts nach", async () => {
    crashReport.report = makeReport(false);

    await crashReport.close();

    expect(crashReport.report).toBeNull();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("ist beim Schließen ohne offenen Bericht ein harmloser Leerlauf", async () => {
    await crashReport.close();

    expect(crashReport.report).toBeNull();
    expect(invoke).not.toHaveBeenCalled();
  });
});
