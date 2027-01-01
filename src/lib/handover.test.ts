import { beforeEach, describe, expect, it } from "vitest";
import { handover, type Handover } from "#lib/handover.svelte";
import type { SessionSummary } from "#lib/history";

const summary: SessionSummary = {
  id: "sess-1",
  project: "/repo-a",
  harness: "claude",
  model: "sonnet",
  title: "Fehleranalyse",
  started_at: 1000,
  updated_at: 2000,
  status: "done",
  cost_usd: 0.12,
  tokens: { input: 500, output: 200 },
  turns: 3,
  can_resume: true,
};

const openHandover: Handover = { kind: "open", summary };
const briefHandover: Handover = { kind: "brief", brief: "Bitte Tests ergänzen", from: "codex" };

describe("handover", () => {
  beforeEach(() => {
    handover.current = null;
  });

  it("startet leer und liefert ohne Übergabe null", () => {
    expect(handover.current).toBeNull();
    expect(handover.take("/repo-a")).toBeNull();
  });

  it("übergibt eine zu öffnende Sitzung genau einmal für dasselbe Repo", () => {
    handover.set("/repo-a", openHandover);

    expect(handover.current).toEqual({ repo: "/repo-a", what: openHandover });
    expect(handover.take("/repo-a")).toEqual(openHandover);
    expect(handover.current).toBeNull();
    expect(handover.take("/repo-a")).toBeNull();
  });

  it("übergibt eine Kurzfassung für einen anderen Agenten", () => {
    handover.set("/repo-a", briefHandover);

    expect(handover.take("/repo-a")).toEqual(briefHandover);
    expect(handover.current).toBeNull();
  });

  it("gibt die Übergabe für ein anderes Repo nicht heraus und behält sie", () => {
    handover.set("/repo-a", openHandover);

    expect(handover.take("/repo-b")).toBeNull();
    expect(handover.current).toEqual({ repo: "/repo-a", what: openHandover });
  });

  it("ersetzt eine vorhandene Übergabe beim erneuten Setzen", () => {
    handover.set("/repo-a", openHandover);
    handover.set("/repo-b", briefHandover);

    expect(handover.take("/repo-a")).toBeNull();
    expect(handover.take("/repo-b")).toEqual(briefHandover);
    expect(handover.current).toBeNull();
  });
});
