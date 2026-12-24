import { describe, expect, it } from "vitest";
import { bomFile, heldText, isReady, type HeldPackage, type HoldReason, type Outdated } from "./care";
import { i18n } from "./i18n/index.svelte";

const outdated = (part: Partial<Outdated>): Outdated => ({
  name: "a",
  current: "1.0.0",
  target: "1.0.1",
  kind: "compatible",
  security: false,
  ...part,
});

const held = (reason: HoldReason, version = "1.0.1"): HeldPackage => ({
  ecosystem: "npm",
  name: "a",
  version,
  file: "package.json",
  reason,
  instead: null,
});

describe("isReady", () => {
  it("zählt weder Wartendes noch neue Hauptversionen", () => {
    expect(isReady(outdated({}))).toBe(true);
    expect(isReady(outdated({ security: true }))).toBe(true);
    expect(isReady(outdated({ ready_on: "2026-12-26" }))).toBe(false);
    expect(isReady(outdated({ kind: "major" }))).toBe(false);
  });
});

describe("heldText", () => {
  it("nennt Paket und Grund", () => {
    i18n.set("de");
    const young = heldText(
      held({ kind: "too-young", published: "2026-12-23T11:00:00Z", ready: "2026-12-26T11:00:00Z" }),
    );
    expect(young).toContain("a 1.0.1");
    expect(young).toContain("26.12.2026");
    expect(heldText(held({ kind: "malware", id: "MAL-1" }))).toContain("MAL-1");
    expect(heldText(held({ kind: "unknown-package" }, ""))).toBe("a (nicht im Verzeichnis)");
  });
});

describe("bomFile", () => {
  it("nennt die Datei nach dem Projektordner", () => {
    expect(bomFile("/home/mia/notizen")).toBe("notizen.cdx.json");
    expect(bomFile("C:\\Projekte\\Meine Notizen\\")).toBe("Meine Notizen.cdx.json");
    expect(bomFile("/")).toBe("projekt.cdx.json");
  });
});
