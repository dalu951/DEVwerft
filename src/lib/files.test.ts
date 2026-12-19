import { describe, expect, it } from "vitest";
import { diffLineTargets, fileName, formatSize, fuzzyScore, parentDir, relativeTo } from "./files";

describe("relativeTo", () => {
  it("macht absolute Pfade im Projekt relativ", () => {
    expect(relativeTo("/home/a/projekt", "/home/a/projekt/src/main.rs")).toBe("src/main.rs");
    expect(relativeTo("/home/a/projekt/", "/home/a/projekt/src/main.rs")).toBe("src/main.rs");
    expect(relativeTo("C:\\code\\app", "C:\\code\\app\\src\\lib.rs")).toBe("src/lib.rs");
  });

  it("lässt relative Pfade stehen und lehnt fremde ab", () => {
    expect(relativeTo("/p", "./src/a.ts")).toBe("src/a.ts");
    expect(relativeTo("/p", "src/a.ts")).toBe("src/a.ts");
    expect(relativeTo("/home/a/projekt", "/home/a/projekt-zwei/x")).toBeNull();
    expect(relativeTo("/home/a/projekt", "/home/a/projekt")).toBe("");
  });
});

describe("diffLineTargets", () => {
  it("rechnet Diff-Zeilen auf Zeilen der neuen Datei um", () => {
    const diff = [
      "diff --git a/x b/x",
      "--- a/x",
      "+++ b/x",
      "@@ -10,4 +10,5 @@ fn main",
      " eins",
      "-alt",
      "+neu",
      "+noch neu",
      " zwei",
      "\\ No newline at end of file",
      "@@ -40 +41 @@",
      " drei",
    ].join("\n");
    expect(diffLineTargets(diff)).toEqual([null, null, null, 10, 10, 11, 11, 12, 13, null, 41, 41]);
  });

  it("kommt mit leerem Diff aus", () => {
    expect(diffLineTargets("")).toEqual([null]);
  });
});

describe("fuzzyScore", () => {
  it("findet Zeichen in Reihenfolge und bevorzugt Dateinamen", () => {
    expect(fuzzyScore("xyz", "src/main.rs")).toBeNull();
    expect(fuzzyScore("", "src/main.rs")).toBe(0);
    const name = fuzzyScore("main", "src/main.rs")!;
    const scattered = fuzzyScore("main", "src/my/app/index.ts")!;
    expect(name).toBeGreaterThan(scattered);
    expect(fuzzyScore("forgemod", "crates/core/src/forge/mod.rs")).not.toBeNull();
  });
});

describe("Pfadhelfer", () => {
  it("zerlegt Pfade und formatiert Größen", () => {
    expect(fileName("src/lib/a.ts")).toBe("a.ts");
    expect(parentDir("src/lib/a.ts")).toBe("src/lib");
    expect(parentDir("a.ts")).toBe("");
    expect(formatSize(512)).toBe("512 B");
    expect(formatSize(2048)).toBe("2.0 KB");
    expect(formatSize(5 * 1024 * 1024)).toBe("5.0 MB");
  });
});
