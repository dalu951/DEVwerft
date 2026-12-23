import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args), Channel: class {} }));

import { withBudget } from "./budget.svelte";
import { t } from "./i18n/index.svelte";
import { ensureTrusted, isGuide, trustQuestion, type OpenPart, type TrustReport } from "./trust.svelte";

const part: OpenPart = {
  path: ".claude/settings.json",
  kind: "settings",
  runs: ["node x.mjs"],
  hidden: false,
  hash: "abc",
  changed: true,
};
const report = (open: OpenPart[]): TrustReport => ({ project: "/a", open, approved: [] });
const answers = (map: Record<string, unknown>) =>
  invoke.mockImplementation(async (command: string) => map[command] ?? null);

describe("ensureTrusted", () => {
  beforeEach(() => {
    invoke.mockReset();
    trustQuestion.answer(false);
  });

  it("fragt nicht, wenn alles freigegeben ist, kein Projekt gewählt ist oder die Vorabfrage scheitert", async () => {
    answers({ trust_report: report([]) });
    await ensureTrusted("/a");
    await ensureTrusted(null);
    invoke.mockImplementation(async () => {
      throw new Error("kaputt");
    });
    await ensureTrusted("/a");
    expect(trustQuestion.report).toBeNull();
  });

  it("startet erst nach der Freigabe und gibt genau das Gezeigte frei", async () => {
    answers({ trust_report: report([part]), trust_approve: report([]) });
    const start = vi.fn(async () => 7);
    const run = withBudget("/a", start);
    await vi.waitFor(() => expect(trustQuestion.report?.open).toEqual([part]));
    expect(start).not.toHaveBeenCalled();
    await trustQuestion.approve();
    expect(await run).toBe(7);
    expect(invoke).toHaveBeenCalledWith("trust_approve", {
      project: "/a",
      seen: [{ path: part.path, hash: "abc" }],
    });
    expect(trustQuestion.report).toBeNull();
  });

  it("startet nach einem Nein nicht", async () => {
    answers({ trust_report: report([part]) });
    const start = vi.fn();
    const run = withBudget("/a", start);
    const refused = expect(run).rejects.toBe(t("trust.declined"));
    await vi.waitFor(() => expect(trustQuestion.report).not.toBeNull());
    trustQuestion.answer(false);
    await refused;
    expect(start).not.toHaveBeenCalled();
  });

  it("zeigt weiter an, was sich seit dem Ansehen geändert hat", async () => {
    const newer = { ...part, hash: "def" };
    answers({ trust_report: report([part]), trust_approve: report([newer]) });
    const run = ensureTrusted("/a");
    await vi.waitFor(() => expect(trustQuestion.report).not.toBeNull());
    await trustQuestion.approve();
    expect(trustQuestion.report?.open).toEqual([newer]);
    answers({ trust_approve: report([]) });
    await trustQuestion.approve();
    await run;
  });

  it("trennt Anleitungen von dem, was ohne Zutun läuft", () => {
    expect(isGuide(part)).toBe(false);
    expect(isGuide({ ...part, kind: "skill" })).toBe(true);
  });
});
