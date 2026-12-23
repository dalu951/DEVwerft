import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { checkLimitApi, readMinutes } from "./checkLimit";

describe("Zeitlimit für Prüfungen", () => {
  beforeEach(() => invoke.mockReset().mockResolvedValue(null));

  it("nimmt nur ganze Minuten im erlaubten Bereich an", () => {
    expect(readMinutes(" 45 ")).toBe(45);
    expect(readMinutes("1")).toBe(1);
    expect(readMinutes("240")).toBe(240);
    for (const text of ["", "0", "241", "1.5", "-3", "1e2", "viel"]) {
      expect(readMinutes(text)).toBeNull();
    }
  });

  it("ruft die Befehle mit den richtigen Namen auf", async () => {
    await checkLimitApi.get();
    await checkLimitApi.save(60);
    expect(invoke.mock.calls).toEqual([["check_limit_get"], ["check_limit_save", { limit: { minutes: 60 } }]]);
  });
});
