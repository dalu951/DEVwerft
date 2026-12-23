import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { crashReport } from "./crashReport.svelte";
import { describeUiError, diagnosticsApi, reportText, watchUiErrors, type Report } from "./diagnostics";
import { i18n } from "./i18n/index.svelte";

const report: Report = {
  crash: { at: "2026-12-23T10:00:00Z", version: "0.1.0", kind: "panic", message: "Index 3", place: "src-tauri/src/lib.rs:5" },
  pending: true,
  log: ["2026-12-23T09:00:00Z  Gestartet"],
  version: "0.1.1",
  system: "linux x86_64",
  webview: "2.50",
};

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(null);
  i18n.set("de");
});

describe("Bericht als Text", () => {
  it("nennt Version, System, Absturz und Protokoll", () => {
    expect(reportText(report)).toBe(
      [
        "DEVwerft 0.1.1 · linux x86_64",
        "WebView 2.50",
        "",
        "Absturz: 2026-12-23T10:00:00Z, DEVwerft 0.1.0",
        "Meldung: Index 3",
        "Stelle: src-tauri/src/lib.rs:5",
        "",
        "Protokoll:",
        "2026-12-23T09:00:00Z  Gestartet",
      ].join("\n"),
    );
  });

  it("geht auch ohne Absturz und auf Englisch", () => {
    i18n.set("en");
    expect(reportText({ ...report, crash: null, log: [], webview: null })).toBe("DEVwerft 0.1.1 · linux x86_64\n\nLog:\nno entries");
    expect(reportText({ ...report, crash: { ...report.crash!, place: null } })).not.toContain("Location");
  });
});

describe("Fehler der Oberfläche", () => {
  const withStack = (error: Error, stack: string) => Object.assign(error, { stack });

  it("nimmt Meldungen nur von der Laufzeit selbst", () => {
    const builtIn = withStack(new TypeError("x is undefined"), "f@tauri://localhost/_app/immutable/chunks/Ab1.js:12:34");
    expect(describeUiError(builtIn)).toBe("Ab1.js:12, TypeError: x is undefined");
    expect(describeUiError(withStack(new Error("Baue einen Shop"), ""))).toBe("Error");
    expect(describeUiError("Baue einen Shop")).toBeNull();
  });

  it("meldet höchstens zwanzig und hört nach dem Abmelden auf", () => {
    const target = new EventTarget();
    const stop = watchUiErrors(target as Window);
    const fire = (type: string, detail: object) => target.dispatchEvent(Object.assign(new Event(type), detail));
    fire("unhandledrejection", { reason: "nur Text" });
    expect(invoke).not.toHaveBeenCalled();
    fire("unhandledrejection", { reason: withStack(new RangeError("zu groß"), "") });
    expect(invoke).toHaveBeenLastCalledWith("diagnostics_ui_error", { detail: "RangeError: zu groß" });
    for (let i = 0; i < 30; i += 1) fire("error", { error: withStack(new TypeError(String(i)), "") });
    expect(invoke).toHaveBeenCalledTimes(20);
    invoke.mockClear();
    const again = watchUiErrors(target as Window);
    stop();
    again();
    fire("error", { error: new TypeError("x") });
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("Ablauf nach einem Absturz", () => {
  it("zeigt nur neue Abstürze von selbst und merkt sich, dass sie gesehen sind", async () => {
    invoke.mockResolvedValueOnce({ ...report, pending: false });
    await crashReport.check();
    expect(crashReport.report).toBeNull();

    invoke.mockResolvedValueOnce(report);
    await crashReport.check();
    expect(crashReport.report?.pending).toBe(true);
    invoke.mockClear();
    await crashReport.close();
    expect(crashReport.report).toBeNull();
    expect(invoke.mock.calls).toEqual([["diagnostics_seen"]]);
  });

  it("lässt sich jederzeit öffnen und bleibt still, wenn der Kern fehlt", async () => {
    invoke.mockResolvedValueOnce({ ...report, pending: false });
    await crashReport.show();
    expect(crashReport.report?.version).toBe("0.1.1");
    invoke.mockClear();
    await crashReport.close();
    expect(invoke).not.toHaveBeenCalled();

    invoke.mockRejectedValueOnce("fehlt");
    await crashReport.check();
    expect(crashReport.report).toBeNull();
  });

  it("schickt beim Öffnen des Formulars nichts mit", async () => {
    await diagnosticsApi.openIssue();
    expect(invoke.mock.calls).toEqual([["diagnostics_open_issue"]]);
  });
});
