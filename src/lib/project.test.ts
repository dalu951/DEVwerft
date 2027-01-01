import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("#lib/tauri", () => ({ invoke }));

import type { DesignChoice } from "#lib/design";
import { i18n } from "#lib/i18n/index.svelte";
import { joinPath, nameProblem, project } from "#lib/project";

beforeEach(() => {
  i18n.set("de");
  invoke.mockReset().mockResolvedValue(null);
});

describe("project-Hilfsfunktionen", () => {
  it("lässt leere und gültige Projektnamen zu", () => {
    expect(nameProblem("")).toBeNull();
    expect(nameProblem("   ")).toBeNull();
    expect(nameProblem("mein-projekt_2026")).toBeNull();
    expect(nameProblem("a".repeat(100))).toBeNull();
    // 100 Codepoints mit Emoji (zählt als 1 Zeichen, nicht als 2 UTF-16-Codeunits)
    expect(nameProblem("🚀".repeat(100))).toBeNull();
  });

  it("weist zu lange Projektnamen in der aktuellen Sprache ab", () => {
    expect(nameProblem("a".repeat(101))).toBe("Höchstens 100 Zeichen.");
    expect(nameProblem("🚀".repeat(101))).toBe("Höchstens 100 Zeichen.");
    i18n.set("en");
    expect(nameProblem("a".repeat(101))).toBe("At most 100 characters.");
  });

  it("weist verbotene Zeichen, Punkte und Steuerzeichen ab", () => {
    for (const bad of ["a<b", "a>b", "a:b", 'a"b', "a/b", "a\\b", "a|b", "a?b", "a*b", "a\u0000b", "a\u001fb", ".", "..", "name.", "  name.  "]) {
      expect(nameProblem(bad), `erwartet Fehler für ${JSON.stringify(bad)}`).toBe(
        'Ohne < > : " / \\ | ? * und nicht mit Punkt am Ende.',
      );
    }
    i18n.set("en");
    expect(nameProblem("a/b")).toBe('No < > : " / \\ | ? * and no trailing dot.');
  });

  it("setzt Pfade ohne doppelte Trenner unter POSIX und Windows zusammen", () => {
    expect(joinPath("", "  app  ")).toBe("app");
    expect(joinPath("/home/user/proj", " app ")).toBe("/home/user/proj/app");
    expect(joinPath("/home/user///", "app")).toBe("/home/user/app");
    expect(joinPath("C:\\Users\\dev", "app")).toBe("C:\\Users\\dev\\app");
    expect(joinPath("C:\\Users\\dev\\\\", "app")).toBe("C:\\Users\\dev\\app");
    expect(joinPath("C:/Users/dev", "app")).toBe("C:/Users/dev/app");
  });
});

describe("project-Aufrufe", () => {
  it("ruft Voraussetzungen, Installation, Starter und Standardordner ab", async () => {
    await project.prerequisites();
    expect(invoke).toHaveBeenLastCalledWith("project_prerequisites");

    await project.installPrerequisites();
    expect(invoke).toHaveBeenLastCalledWith("project_install_prerequisites");

    await project.starters();
    expect(invoke).toHaveBeenLastCalledWith("project_starters");

    await project.defaultParent();
    expect(invoke).toHaveBeenLastCalledWith("project_default_parent");
  });

  it("legt Projekte mit Standard- und expliziten Optionen an", async () => {
    await project.create("app", "/home/dev", "demo");
    expect(invoke).toHaveBeenLastCalledWith("project_create", {
      request: { kind: "app", parent: "/home/dev", name: "demo", starter: "blank", design: null },
    });

    const design: DesignChoice = {
      schema: 1,
      style: "klar",
      primary: "#2563eb",
      tint: "neutral",
      font: "sans",
      headingFont: "sans",
      textSize: "normal",
      radius: 10,
      density: "normal",
      shadow: "soft",
      motion: "calm",
      mode: "auto",
      width: "normal",
      highContrast: false,
    };
    await project.create("game", "/home/dev", "spiel", "web-static", design);
    expect(invoke).toHaveBeenLastCalledWith("project_create", {
      request: { kind: "game", parent: "/home/dev", name: "spiel", starter: "web-static", design },
    });
  });
});
