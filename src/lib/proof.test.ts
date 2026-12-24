import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, listen, ensureTrusted } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn(), ensureTrusted: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("#lib/trust.svelte", () => ({ ensureTrusted }));

import { i18n } from "./i18n/index.svelte";
import {
  activityText,
  alarmText,
  gapText,
  lacking,
  outcomeText,
  proofApi,
  survivors,
  type Fault,
  type ProofState,
  type Reason,
  type Verdict,
} from "./proof.svelte";

const fault = (verdict: Verdict): Fault => ({ path: "a.js", line: 3, before: "a < b", after: "a >= b", verdict });
const state = (part: Partial<ProofState>): ProofState => ({ activity: null, planned: 0, faults: [], coverage: null, outcome: null, ...part });

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(null);
  listen.mockReset().mockResolvedValue(() => {});
  ensureTrusted.mockReset().mockResolvedValue(undefined);
});
afterEach(() => i18n.set("de"));

describe("Testprobe", () => {
  it("startet erst nach der Freigabe des Projekts", async () => {
    await proofApi.start("/p", 5);
    expect(ensureTrusted).toHaveBeenCalledWith("/p");
    expect(invoke).toHaveBeenCalledWith("proof_start", { project: "/p", minutes: 5 });

    invoke.mockClear();
    ensureTrusted.mockRejectedValue(new Error("abgelehnt"));
    await expect(proofApi.start("/p", 5)).rejects.toThrow("abgelehnt");
    expect(invoke).not.toHaveBeenCalled();
  });

  it("reicht die übrigen Aufrufe weiter", async () => {
    await proofApi.look("/p");
    await proofApi.view("/p");
    await proofApi.stop("/p");
    await proofApi.clear("/p");
    expect(invoke.mock.calls).toEqual(["proof_look", "proof_view", "proof_stop", "proof_clear"].map((name) => [name, { project: "/p" }]));
    i18n.set("en");
    await proofApi.brief("/p");
    expect(invoke).toHaveBeenLastCalledWith("proof_brief", { project: "/p", answer: "en" });
  });

  it("hört nur auf das eigene Projekt", async () => {
    const changed = vi.fn();
    await proofApi.onChanged("/p", changed);
    const handler = listen.mock.calls[0][1];
    handler({ payload: "/anderes" });
    expect(changed).not.toHaveBeenCalled();
    handler({ payload: "/p" });
    expect(changed).toHaveBeenCalledOnce();
  });

  it("nennt den Test oder die ganze Datei", () => {
    expect(alarmText({ kind: "skipped", path: "a.test.js", name: "summe" })).toBe("Übersprungen: summe");
    expect(alarmText({ kind: "removed", path: "a.test.js", name: null })).toBe("Entfernt: a.test.js");
    expect(alarmText({ kind: "none-ran", path: "Tests (Node)", name: null })).toBe("Kein einziger Test lief: Tests (Node)");
  });

  it("sagt, woran gerade gearbeitet wird", () => {
    expect(activityText(state({}))).toBe("Probe beginnt");
    expect(activityText(state({ activity: "copying" }))).toBe("Kopie wird angelegt");
    const trying = state({ activity: "trying", planned: 2, faults: [fault("caught")] });
    expect(activityText(trying)).toBe("Fehler 2 von 2 wird ausprobiert");
    // Nach dem letzten zählt die Anzeige nicht über das Ende hinaus.
    trying.faults.push(fault("caught"));
    expect(activityText(trying)).toBe("Fehler 2 von 2 wird ausprobiert");
  });

  it("fasst das Ergebnis zusammen", () => {
    const done = (faults: Fault[], left = 0) => outcomeText(state({ faults, outcome: { outcome: "done", left } }));
    expect(done([fault("caught"), fault("caught"), fault("unusable")])).toEqual({ text: "Die Tests haben alle 2 eingebauten Fehler bemerkt.", tone: "ok" });
    expect(done([fault("caught"), fault("survived")], 4)).toEqual({
      text: "1 von 2 eingebauten Fehlern hat kein Test bemerkt. 4 weitere kamen aus Zeitgründen nicht dran.",
      tone: "warn",
    });
    expect(done([fault("unusable")])).toEqual({ text: "Kein eingebauter Fehler ließ sich auswerten.", tone: "neutral" });
    expect(outcomeText(state({}))).toEqual({ text: "Probe beginnt", tone: "neutral" });
    expect(outcomeText(state({ outcome: { outcome: "nothing" } })).tone).toBe("neutral");
    expect(outcomeText(state({ outcome: { outcome: "no-tests" } })).tone).toBe("warn");
    expect(outcomeText(state({ outcome: { outcome: "stopped" } })).text).toBe("Angehalten, bevor ein Fehler ausprobiert war.");
    expect(outcomeText(state({ faults: [fault("caught")], outcome: { outcome: "stopped" } })).text).toBe(
      "Die Tests haben den eingebauten Fehler bemerkt. Die Probe wurde vorher angehalten.",
    );
    for (const reason of ["setup", "missing", "red", "none-ran", "timed-out"] satisfies Reason[]) {
      const { text, tone } = outcomeText(state({ outcome: { outcome: "unusable", reason, output: "" } }));
      expect(text).not.toContain("proof.");
      expect(tone).toBe("warn");
    }
  });

  it("weiß, wann es etwas nachzubessern gibt", () => {
    const gap = { path: "a.js", ranges: [[3, 5], [9, 9]] as [number, number][] };
    expect(lacking(state({ faults: [fault("caught"), fault("unusable")] }))).toBe(false);
    expect(lacking(state({ faults: [fault("survived")] }))).toBe(true);
    expect(lacking(state({ coverage: { lines: 4, covered: 0, gaps: [gap] } }))).toBe(true);
    expect(survivors(state({ faults: [fault("caught"), fault("survived")] }))).toHaveLength(1);
    expect(gapText(gap)).toBe("a.js, Zeilen 3 bis 5, 9");
    expect(gapText({ path: "a.js", ranges: [[6, 6]] })).toBe("a.js, Zeile 6");
  });
});
