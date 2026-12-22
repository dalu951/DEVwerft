import { describe, expect, it } from "vitest";
import { isImagePath, isMarkdownPath, normalizeEditorPrefs, parseFileError } from "./files";

describe("files helpers", () => {
  it("detects markdown and image extensions", () => {
    expect(isMarkdownPath("README.md")).toBe(true);
    expect(isMarkdownPath("docs/guide.markdown")).toBe(true);
    expect(isMarkdownPath("src/main.rs")).toBe(false);

    expect(isImagePath("assets/logo.png")).toBe(true);
    expect(isImagePath("icon.SVG")).toBe(true);
    expect(isImagePath("archive.zip")).toBe(false);
  });

  it("clamps editor preferences safely", () => {
    expect(normalizeEditorPrefs({ fontSize: 99, wordWrap: true, tabSize: 4 })).toEqual({
      fontSize: 18,
      wordWrap: true,
      tabSize: 4,
    });
    expect(normalizeEditorPrefs({ fontSize: 4, wordWrap: false, tabSize: 3 as unknown as 2 })).toEqual({
      fontSize: 12,
      wordWrap: false,
      tabSize: 2,
    });
  });

  it("parses structured backend file error codes", () => {
    expect(parseFileError("[changed_on_disk] Datei geändert")).toEqual({
      code: "changed_on_disk",
      message: "Datei geändert",
    });
    expect(parseFileError("Error: [invalid_pattern] regex kaputt")).toEqual({
      code: "invalid_pattern",
      message: "regex kaputt",
    });
    expect(parseFileError("sonstiger Fehler")).toEqual({
      code: null,
      message: "sonstiger Fehler",
    });
  });
});
