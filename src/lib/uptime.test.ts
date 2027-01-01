import { afterEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { i18n, t } from "./i18n/index.svelte";
import { beingRepaired, checkedText, canRepair, day, faultText, faultWish, repairText, republishHelps, restartCommand, restartHelps, troubleHelp, troubleTitle, topicText, uptimeApi, type Fault, type Trouble } from "./uptime";

it("setzt hinter „Min.“ keinen zweiten Punkt", () => {
  i18n.set("de");
  const before = (seconds: number) => checkedText(Date.now() / 1000 - seconds);
  expect(before(301)).toBe("Zuletzt nachgesehen vor 5 Min.");
  expect(before(1)).toBe("Zuletzt nachgesehen gerade eben.");
});

const AT = Date.UTC(2027, 0, 15, 12) / 1000;
const fault = (over: Partial<Fault> = {}): Fault => ({ name: "TypeError", code: null, place: null, route: null, count: 1, first: AT, last: AT, ...over });
const all: Trouble[] = [
  { trouble: "down", code: null, since: AT },
  { trouble: "down", code: 502, since: AT },
  { trouble: "elsewhere", since: AT },
  { trouble: "untrusted", until: null, since: AT },
  { trouble: "untrusted", until: AT, since: AT },
  { trouble: "certificate-soon", until: AT },
  { trouble: "domain-soon", name: "notizen.com", until: AT },
  { trouble: "faults", faults: [fault()] },
];

afterEach(() => i18n.set("de"));

describe("Wächter", () => {
  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    await uptimeApi.get("/p");
    await uptimeApi.check("/p");
    await uptimeApi.save("/p", { enabled: true, domain: false, address: null });
    await uptimeApi.repair("/p");
    await uptimeApi.repairAlone("/p", true);
    await uptimeApi.wishReports("/p", ["a"], "Bitte");
    await uptimeApi.settleReports("/p", ["a"]);
    expect(invoke.mock.calls).toEqual([
      ["uptime_get", { project: "/p" }],
      ["uptime_check", { project: "/p" }],
      ["uptime_save", { project: "/p", enabled: true, domain: false, address: null }],
      ["uptime_repair", { project: "/p" }],
      ["uptime_repair_alone", { project: "/p", alone: true }],
      ["uptime_reports_wish", { project: "/p", ids: ["a"], note: "Bitte" }],
      ["uptime_reports_settle", { project: "/p", ids: ["a"] }],
    ]);
  });

  it("sagt, wie oft und wo etwas gemeldet wurde", () => {
    i18n.set("de");
    const report = { id: "a", text: "Suche leer", page: "/", at: Date.now() / 1000 - 1, hidden: [] };
    expect(topicText({ page: "/", reports: [report] })).toBe("1 Meldung, auf der Seite /, gerade eben");
    expect(topicText({ page: null, reports: [report, report] })).toBe("2 Meldungen, gerade eben");
  });

  it("hat für jede Störung Titel und Hilfe in beiden Sprachen", () => {
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      const titles = all.map(troubleTitle);
      expect(new Set(titles).size).toBe(all.length);
      const help = all.flatMap((x) => [troubleHelp(x, true), troubleHelp(x, false)]);
      for (const text of [...titles, ...help]) expect(text).not.toMatch(/uptime\.|\{/);
    }
  });

  it("nennt Datum und Fehlernummer", () => {
    i18n.set("de");
    expect(day(AT)).toBe("15. Januar 2027");
    expect(troubleTitle(all[1])).toContain("502");
    expect(troubleTitle(all[6])).toContain("notizen.com läuft am 15. Januar 2027 ab");
  });

  it("bietet erneutes Übertragen nur an, wo es hilft", () => {
    expect(all.filter(republishHelps).map((x) => x.trouble)).toEqual(["down", "down", "elsewhere"]);
    expect(troubleHelp(all[0], true)).toBe(t("uptime.help.server"));
    expect(restartCommand("https://notizen.example.de/app")).toBe("DOMAIN=notizen.example.de docker compose up -d --force-recreate");
  });

  it("führt je Ursache dorthin, wo es hilft", () => {
    const down = (cause: "address" | "provider" | "files" | null): Trouble => ({ trouble: "down", code: 503, cause, since: AT });
    const causes = (["address", "provider", "files", null] as const).map(down);
    expect(causes.map(republishHelps)).toEqual([false, false, true, true]);
    expect(causes.map(restartHelps)).toEqual([false, false, false, true]);
    expect(restartHelps(all[7])).toBe(false);
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      expect(new Set(causes.map((x) => troubleHelp(x, false))).size).toBe(4);
    }
  });

  it("sagt, wie weit die Reparatur ist", () => {
    const reason = "Der Agent hat keine scheiternden Tests geschrieben. Der Ablauf hält vor der Umsetzung an.";
    const reports = [
      { state: "underway", waits: false },
      { state: "underway", waits: true },
      { state: "ready", at: AT, left: 0 },
      { state: "ready", at: AT, left: 2 },
      { state: "given-up", reason },
    ] as const;
    expect(reports.map(canRepair)).toEqual([false, false, false, false, true]);
    expect(canRepair(null)).toBe(true);
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      const texts = reports.map(repairText);
      expect(new Set(texts).size).toBe(5);
      for (const text of texts) expect(text).not.toMatch(/uptime\.|\{/);
      expect(texts[4].includes(reason)).toBe(locale === "de");
    }
  });

  it("braucht den Menschen nicht, solange der Agent alles Gestörte repariert", () => {
    const faults: Trouble = { trouble: "faults", faults: [fault()] };
    const underway = { alone: true, report: { state: "underway", waits: false } } as const;
    expect(beingRepaired({ troubles: [faults], repair: underway })).toBe(true);
    expect(beingRepaired({ troubles: [faults], repair: { alone: true, report: null } })).toBe(false);
    expect(beingRepaired({ troubles: [faults, { trouble: "certificate-soon", until: AT }], repair: underway })).toBe(false);
    expect(beingRepaired({ troubles: [], repair: underway })).toBe(false);
  });

  it("macht aus Fehlern einen Wunsch", () => {
    i18n.set("de");
    expect(faultText(fault())).toBe("TypeError, 1 Mal");
    const full = fault({ code: "ERR_X", place: "server/app.js:12", route: "GET /api/entries/:id", count: 3 });
    expect(faultWish([full, fault()]).split("\n").slice(1)).toEqual([
      "- TypeError (ERR_X), in server/app.js:12, bei GET /api/entries/:id, 3 Mal",
      "- TypeError, 1 Mal",
    ]);
  });
});
