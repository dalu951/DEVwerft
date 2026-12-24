import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { i18n } from "#lib/i18n/index.svelte";
import { quota, quotaText } from "./quota.svelte";

const now = new Date(2026, 11, 24, 12, 0);
const at = (day: number, hour: number) => new Date(2026, 11, day, hour, 20).getTime() / 1000;

beforeAll(() => i18n.set("de"));
afterEach(() => i18n.set("de"));

describe("Restkontingent", () => {
  it("nennt je Zeitraum den Rest und wann er neu zählt", () => {
    const windows = [
      { left: 62, minutes: 300, until: at(24, 14) },
      { left: 80, minutes: 10080, until: at(29, 9) },
    ];
    expect(quotaText(windows, now)).toMatch(/^Restkontingent: 62\s% bis 14:20 · 80\s% bis 29\. Dez\.?, 09:20$/);
    i18n.set("en");
    expect(quotaText(windows, now)).toMatch(/^Quota left: 62% until /);
  });

  it("lässt abgelaufene Zeiträume weg", () => {
    expect(quotaText([{ left: 3, minutes: 300, until: at(24, 11) }], now)).toBeNull();
    expect(quotaText([], now)).toBeNull();
  });

  it("kommt ohne Zeitangabe aus", () => {
    expect(quotaText([{ left: 0, minutes: null, until: null }], now)).toMatch(/^Restkontingent: 0\s%$/);
  });

  it("merkt sich den Stand je Agent", () => {
    const windows = [{ left: 5, minutes: 300, until: null }];
    quota.set("codex", windows);
    expect(quota.of("codex")).toEqual(windows);
    expect(quota.of("claude")).toEqual([]);
    expect(quota.of(null)).toEqual([]);
  });
});
