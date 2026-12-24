import { beforeAll, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { i18n } from "#lib/i18n/index.svelte";
import {
  antigravityLogin,
  approvalTitle,
  askHint,
  autonomyHint,
  commandAccess,
  commandNote,
  compatHint,
  fitAutonomy,
  toolLabel,
  versionLabel,
  type HarnessInfo,
} from "./harness";

beforeAll(() => i18n.set("de"));

const base: HarnessInfo = {
  kind: "claude",
  label: "Claude Code",
  target: "claude",
  installed: true,
  version: "1.0",
  compat: "checked",
  autonomy: ["read-only", "careful", "autonomous"],
  model_apis: ["anthropic"],
  setup_scope: "home",
  live_questions: true,
  asks_questions: true,
  steerable: true,
};

describe("harness helpers", () => {
  it("wählt engste unterstützte Freiheitsstufe", () => {
    expect(fitAutonomy(base, "careful")).toBe("careful");
    expect(fitAutonomy({ ...base, autonomy: ["autonomous"] }, "read-only")).toBe("autonomous");
    expect(fitAutonomy(undefined, "read-only")).toBe("read-only");
  });

  it("zeigt Hinweis nur bei eingeschränkter Freiheitsstufe", () => {
    expect(autonomyHint(base)).toBeNull();
    expect(autonomyHint(undefined)).toBeNull();
    expect(autonomyHint({ ...base, autonomy: ["careful", "autonomous"] })).toContain("Claude Code");
  });

  it("sagt, wenn ein Agent nur um Freigaben bittet", () => {
    expect(askHint(base)).not.toContain("Claude Code");
    expect(askHint({ ...base, label: "Gemini CLI", asks_questions: false })).toMatch(/Gemini CLI .*keine Fragen/);
  });

  it("sagt vor dem Start, wenn Befehle gesperrt bleiben", async () => {
    expect(commandNote("open", false)).toBeNull();
    expect(commandNote("protection-off", false)).toMatch(/ausgeschaltet.*nur Dateien/);
    expect(commandNote("needs-protection", true)).toMatch(/vollem Schutz.*fragt dich/);
    invoke.mockResolvedValue("open");
    await commandAccess("claude", "/p");
    expect(invoke).toHaveBeenCalledWith("session_command_access", { harness: "claude", project: "/p" });
  });

  it("liefert verständliche Titel für Freigaben", () => {
    expect(approvalTitle("Bash")).toBeTruthy();
    expect(approvalTitle("Edit")).toBeTruthy();
    expect(approvalTitle("Write")).toBeTruthy();
    expect(approvalTitle("WebFetch")).toBeTruthy();
    expect(approvalTitle("WebSearch")).toBeTruthy();
    expect(approvalTitle("ExitPlanMode")).toBeTruthy();
    expect(approvalTitle("CustomTool")).toBeTruthy();
  });

  it("zeigt zu jeder installierten Version, ob sie geprüft ist", () => {
    expect(versionLabel(base)).toBe("1.0 · geprüft");
    expect(compatHint(base)).toBeNull();
    const newer: HarnessInfo = { ...base, compat: "unchecked" };
    expect(versionLabel(newer)).toBe("1.0 · ungeprüft");
    expect(compatHint(newer)).toContain("Update von DEVwerft");
    const older: HarnessInfo = { ...base, compat: "outdated" };
    expect(versionLabel(older)).toBe("1.0 · ungeprüft");
    expect(compatHint(older)).toContain("erneuerst du Claude Code");
    const missing: HarnessInfo = { ...base, installed: false, version: null, compat: null };
    expect(versionLabel(missing)).toBe("nicht installiert");
    expect(compatHint(missing)).toBeNull();
  });

  it("nennt die Anmeldung bei Antigravity CLI je System", () => {
    expect(antigravityLogin("Linux x86_64")).toBe("AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy login");
    expect(antigravityLogin("Win32")).toBe("$env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE='true'; agy login");
    for (const platform of ["MacIntel", ""]) expect(antigravityLogin(platform)).toBe("agy login");
    expect(toolLabel("run_command")).toBe(toolLabel("Bash"));
    expect(toolLabel("invoke_subagent")).toBe(toolLabel("Task"));
  });
});
