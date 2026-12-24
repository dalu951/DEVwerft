import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { changelogSection, installNotes, releaseNotes } from "./release-notes.mjs";

const log = "# Changelog\n\n## [1.1.0] – 2027-01-02\n\n### Neue Funktionen\n\n- Suche\n\n## [1.0.0] – 2027-01-01\n\n- Start\n";
const signed = { WINDOWS_SIGNED: "true", MACOS_SIGNED: "true", UPDATER: "true" };

describe("Text der Release-Seite", () => {
  it("nimmt genau den Abschnitt der Version", () => {
    expect(changelogSection(log, "1.1.0")).toBe("### Neue Funktionen\n\n- Suche");
    expect(changelogSection(log, "1.0.0")).toBe("- Start");
    expect(changelogSection(log, "1.0")).toBeNull();
  });

  it("bricht ab, wenn der Abschnitt fehlt", () => {
    expect(() => releaseNotes(log, "v2.0.0", {})).toThrow("v2.0.0");
  });

  it("warnt nur vor dem, was wirklich unsigniert ist", () => {
    expect(installNotes(signed)).not.toMatch(/signiert|Updates/);
    expect(installNotes({ ...signed, MACOS_SIGNED: "false" })).toContain("unter macOS nicht");
    expect(installNotes({})).toContain("unter Windows und macOS nicht");
    expect(installNotes({ ...signed, UPDATER: "" })).toContain("sucht nicht selbst nach Updates");
  });

  it("führt in beiden Sprachen zur Anleitung für die Nachweise", () => {
    expect(installNotes(signed).match(/docs\/nachweise\.md/g)).toHaveLength(2);
  });

  it("die aktuelle Version steht im Changelog", () => {
    const { version } = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
    expect(releaseNotes(readFileSync("CHANGELOG.md", "utf8"), `v${version}`, signed)).toContain("## Installieren");
  });
});
