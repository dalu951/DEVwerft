import { describe, expect, it } from "vitest";
import { parseDefaultAgent, parseDefaultAutonomy } from "./prefs.svelte";

describe("Voreinstellungen", () => {
  it("validiert den Standard-Agenten", () => {
    expect(parseDefaultAgent("claude")).toBe("claude");
    expect(parseDefaultAgent("codex")).toBe("codex");
    expect(parseDefaultAgent("opencode")).toBe("opencode");
    expect(parseDefaultAgent("unknown")).toBe("");
    expect(parseDefaultAgent(null)).toBe("");
  });

  it("validiert die Standard-Autonomie mit vorsichtigem Fallback", () => {
    expect(parseDefaultAutonomy("autonomous")).toBe("autonomous");
    expect(parseDefaultAutonomy("careful")).toBe("careful");
    expect(parseDefaultAutonomy("read-only")).toBe("careful");
    expect(parseDefaultAutonomy(undefined)).toBe("careful");
  });
});
