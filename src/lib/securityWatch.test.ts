import { describe, expect, it } from "vitest";
import { uncheckedText } from "./care";
import { i18n } from "./i18n/index.svelte";
import {
  checkState,
  formatCursor,
  formatWatchTime,
  isProjectExcluded,
  toggleProjectExcluded,
  totalFindings,
  type CheckRecord,
  type WatchSettings,
} from "./securityWatch";

const baseSettings: WatchSettings = {
  enabled: true,
  interval_hours: 24,
  notify: true,
  excluded: ["/other"],
};

describe("securityWatch", () => {
  it("erkennt und schaltet ausgenommene Projekte um", () => {
    expect(isProjectExcluded(baseSettings, "/app")).toBe(false);
    expect(isProjectExcluded(baseSettings, "/other")).toBe(true);

    const excluded = toggleProjectExcluded(baseSettings, "/app", false);
    expect(excluded.excluded).toEqual(["/other", "/app"]);

    const readded = toggleProjectExcluded(excluded, "/app", true);
    expect(readded.excluded).toEqual(["/other"]);
    expect(baseSettings.excluded).toEqual(["/other"]);
  });

  it("formatiert Datenbankstand und Zeitpunkte robust", () => {
    expect(formatCursor("")).toBe("–");
    expect(formatCursor("kein-datum")).toBe("kein-datum");
    expect(formatCursor("2026-12-19T02:30:00Z")).not.toBe("–");
    expect(formatWatchTime(0)).toBe("–");
    expect(formatWatchTime(1_766_111_400)).not.toBe("–");
  });

  it("zählt Schwachstellen und Zugangsdaten zusammen", () => {
    const record: CheckRecord = {
      started: 10,
      finished: 12,
      trigger: "manual",
      ecosystems: ["npm"],
      packages: 5,
      unchecked: [],
      vulnerabilities: [
        {
          id: "GHSA-1",
          aliases: [],
          summary: "Issue",
          severity: "high",
          package: "pkg",
          version: "1.0.0",
          file: "package-lock.json",
          fixed: "1.0.1",
        },
      ],
      secrets: [{ file: ".env", line: 1, rule: "Token", preview: "tok_***" }],
      database: {},
      new_advisories: 1,
      errors: [],
    };
    expect(totalFindings(null)).toBe(0);
    expect(totalFindings(record)).toBe(2);
  });

  it("nennt eine Prüfung nur sauber, wenn alles geprüft wurde", () => {
    const record = { vulnerabilities: [], secrets: [], errors: [], unchecked: [] } as unknown as CheckRecord;
    const open = [{ file: "mix.lock", reason: "unknown-format" as const, count: 0 }];
    expect(checkState(record)).toBe("clean");
    expect(checkState({ ...record, unchecked: open })).toBe("partial");
    expect(checkState({ ...record, unchecked: open, errors: ["kein Netz"] })).toBe("issues");
  });

  it("hat für jeden Grund einen Text in beiden Sprachen", () => {
    const reasons = ["no-lockfile", "unknown-format", "unreadable", "unpinned", "foreign-source"] as const;
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      for (const reason of reasons) {
        expect(uncheckedText({ file: "x", reason, count: 2 })).not.toMatch(/security\.|\{/);
      }
    }
    i18n.set("de");
    expect(uncheckedText({ file: "x", reason: "unpinned", count: 1 })).toBe("1 Paket ohne feste Version.");
  });
});
