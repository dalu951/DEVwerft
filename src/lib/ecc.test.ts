import { afterEach, beforeEach, describe, expect, expectTypeOf, it } from "vitest";
import {
  healthLabel,
  type DoctorIssue,
  type EccState,
  type EccStatus,
  type Health,
  type NodeState,
  type TargetStatus,
} from "#lib/ecc";
import { i18n } from "#lib/i18n/index.svelte";

const allHealthStates: Health[] = ["healthy", "needs-setup", "warnings", "errors", "blocked"];

describe("ecc", () => {
  beforeEach(() => i18n.set("de"));
  afterEach(() => i18n.set("de"));

  it("liefert deutsche Bezeichnungen für alle Gesundheitszustände", () => {
    expect(healthLabel.healthy).toBe("Alles in Ordnung");
    expect(healthLabel["needs-setup"]).toBe("Einrichtung nötig");
    expect(healthLabel.warnings).toBe("Hinweise");
    expect(healthLabel.errors).toBe("Fehler");
    expect(healthLabel.blocked).toBe("Blockiert");
  });

  it("aktualisiert alle healthLabel-Getter dynamisch bei Sprachwechsel", () => {
    i18n.set("en");
    expect(allHealthStates.map((state) => healthLabel[state])).toEqual([
      "All good",
      "Setup needed",
      "Warnings",
      "Errors",
      "Blocked",
    ]);

    i18n.set("de");
    expect(allHealthStates.map((state) => healthLabel[state])).toEqual([
      "Alles in Ordnung",
      "Einrichtung nötig",
      "Hinweise",
      "Fehler",
      "Blockiert",
    ]);
  });

  it("deckt alle Zustandsvarianten von NodeState, EccState und EccStatus typisiert ab", () => {
    const nodeStates: NodeState[] = [
      { state: "missing" },
      { state: "too-old", version: "18.0.0" },
      { state: "ok", version: "22.11.0" },
    ];

    const issue: DoctorIssue = {
      severity: "warning",
      code: "HOOK_MISSING",
      message: "Hook fehlt",
    };

    const target: TargetStatus = {
      target: "claude",
      adapter_id: "claude-code",
      health: "warnings",
      issues: [issue],
    };

    const eccStates: EccState[] = [
      { state: "unknown" },
      { state: "not-installed" },
      { state: "installed", version: "1.4.0", targets: [target] },
      { state: "unreadable", reason: "Datei beschädigt" },
    ];

    const status: EccStatus = {
      node: nodeStates[2],
      ecc: eccStates[2],
      health: "warnings",
    };

    expect(status.node.state).toBe("ok");
    expect(status.ecc.state).toBe("installed");
    expect(healthLabel[status.health]).toBe("Hinweise");
    expectTypeOf(status.health).toEqualTypeOf<Health>();
  });
});
