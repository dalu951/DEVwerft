import { afterEach, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import type { Gap } from "./careReport";
import { i18n, t } from "./i18n/index.svelte";
import { calmText, canMend, gapsOf, holdText, link, names, nextSteps, shieldApi, type Hold, type ShieldState, type Standing } from "./shield";

const gap = (over: Partial<Gap> = {}): Gap => ({ block: "marked", versions: ["4.0.0"], ids: ["GHSA-1"], severity: "high", fixable: true, harmful: false, ...over });
const view = (standing: Standing, over: Partial<ShieldState> = {}) =>
  ({ server: false, direct: false, alone: false, hold: null, checked_at: 1, missed: false, cares: true, working: false, ...standing, ...over }) as ShieldState;
const ready = { state: "ready", commit: "c", closes: [gap()], left: [] } as Standing;

afterEach(() => i18n.set("de"));

it("ruft die Befehle mit den richtigen Namen auf", async () => {
  await shieldApi.get("/p");
  await shieldApi.check("/p");
  await shieldApi.mend("/p");
  await shieldApi.alone("/p", true);
  expect(invoke.mock.calls).toEqual([
    ["shield_get", { project: "/p" }],
    ["shield_check", { project: "/p" }],
    ["shield_mend", { project: "/p" }],
    ["shield_alone", { project: "/p", alone: true }],
  ]);
});

it("sagt bei einer bereiten Korrektur, wer sie online stellt", () => {
  expect(nextSteps(view(ready))).toEqual([t("shield.ready")]);
  expect(nextSteps(view(ready, { alone: true }))).toEqual([t("shield.ready.alone")]);
  expect(nextSteps(view(ready, { server: true }))).toEqual([t("shield.ready.server")]);
  // Auf den eigenen Server bringt es DEVwerft, aber nie ohne Klick.
  expect(nextSteps(view(ready, { server: true, direct: true, alone: true }))).toEqual([t("shield.ready")]);
  const held = view({ ...ready, left: [gap({ block: "offen" })] } as Standing, { alone: true, hold: { hold: "changes" } });
  expect(nextSteps(held)).toEqual([t("shield.ready"), t("shield.hold.changes"), t("shield.left", { names: "offen" })]);
  expect(names(gapsOf(held))).toBe("marked, offen");
});

it("sagt ohne Korrektur, was geschieht", () => {
  const step = (over: Partial<Gap>, state: Partial<ShieldState> = {}) => nextSteps(view({ state: "open", gaps: [gap(over)] }, state));
  expect(step({})).toEqual([t("shield.cares")]);
  expect(step({}, { working: true })).toEqual([t("shield.working")]);
  expect(step({}, { cares: false })).toEqual([t("shield.attended")]);
  expect(step({ fixable: false })).toEqual([t("shield.waiting")]);
  expect(step({ harmful: true })).toEqual([t("shield.harmful")]);
  expect([gap(), gap({ fixable: false })].map((g) => canMend(view({ state: "open", gaps: [g] })))).toEqual([true, false]);
  expect(canMend(view({ state: "open", gaps: [gap()] }, { working: true }))).toBe(false);
  expect(step({ harmful: true }, { server: true })).toEqual([t("shield.harmful.server")]);
});

it("nennt jeden Grund, warum trotz Automatik gefragt wird", () => {
  const holds: Hold[] = [
    { hold: "changes" },
    { hold: "checks" },
    { hold: "look" },
    ...(["open", "conflicts", "blocked", "setback"] as const).map((why): Hold => ({ hold: "refused", refused: { why } })),
    { hold: "refused", refused: { why: "failed", message: "Angehalten." } },
  ];
  expect(new Set(holds.map(holdText)).size).toBe(holds.length);
  expect(holdText(holds[7])).toContain("Angehalten.");
});

it("bleibt ruhig, wenn nichts zu tun ist", () => {
  const fine = view({ state: "fine", blocks: 3, unchecked: true });
  expect(calmText(fine)).toBe(`${t("shield.fine", { count: 3 })} ${t("shield.unchecked")}`);
  expect(calmText(view({ state: "fine", blocks: 0, unchecked: false }))).toBe(t("shield.fine.none"));
  expect(calmText(view({ state: "unknown" }))).toBe(t("shield.soon"));
  expect(calmText(view({ state: "unknown" }, { missed: true }))).toBe(t("shield.missed"));
  expect(nextSteps(fine)).toEqual([]);
  expect(gapsOf(fine)).toEqual([]);
  expect(link("GHSA-1")).toBe("https://osv.dev/vulnerability/GHSA-1");
});
