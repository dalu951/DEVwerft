import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { checksumText, matchAssets } from "./release-proof.mjs";

const sha = (text) => createHash("sha256").update(text).digest("hex");
const PACKAGES = ["D-setup.exe", "D.msi", "D.dmg", "D.app.tar.gz", "D.AppImage", "D.deb", "D.rpm"];
const built = PACKAGES.map((name) => ({ name, sha256: sha(name) }));
const assets = PACKAGES.map((name) => ({ name, digest: `sha256:${sha(name)}` }));

describe("Abgleich mit der Release-Seite", () => {
  it("übernimmt die Namen der Release-Seite", () => {
    // GitHub ersetzt manche Zeichen beim Hochladen.
    const renamed = assets.map((a) => (a.name === "D.app.tar.gz" ? { ...a, name: "D_1.0.0_universal.app.tar.gz" } : a));
    const { files, errors } = matchAssets(built, renamed, []);
    expect(errors).toEqual([]);
    expect(files).toContainEqual({ name: "D_1.0.0_universal.app.tar.gz", sha256: sha("D.app.tar.gz") });
  });

  it("lehnt Dateien ab, die der Lauf nicht gebaut hat", () => {
    const foreign = [...assets, { name: "extra.exe", digest: `sha256:${sha("fremd")}` }];
    expect(matchAssets(built, foreign, []).errors).toEqual(["extra.exe auf der Release-Seite stammt nicht aus diesem Lauf."]);
  });

  it("lehnt fehlende Pakete und fehlende Prüfsummen ab", () => {
    expect(matchAssets(built, assets.slice(1), []).errors).toEqual(["Auf der Release-Seite fehlt ein Paket mit -setup.exe."]);
    const silent = assets.map((a) => (a.name === "D.deb" ? { name: a.name, digest: null } : a));
    expect(matchAssets(built, silent, []).errors).toEqual(["GitHub nennt keine Prüfsumme für D.deb."]);
  });

  it("lehnt eine Update-Liste ab, die nicht aus dem Lauf stammt", () => {
    const list = { name: "latest.json", sha256: sha("liste") };
    const on = (text) => [...assets, { name: "latest.json", digest: `sha256:${sha(text)}` }];
    expect(matchAssets([...built, list], on("liste"), []).files).toContainEqual(list);
    expect(matchAssets([...built, list], on("anders"), []).errors).toEqual(["latest.json auf der Release-Seite stammt nicht aus diesem Lauf."]);
  });

  it("übergeht Nachweise eines früheren Anlaufs", () => {
    const more = [...assets, { name: "SHA256SUMS", digest: "sha256:alt" }];
    const { files, errors } = matchAssets(built, more, ["SHA256SUMS"]);
    expect(errors).toEqual([]);
    expect(files.map((f) => f.name)).toEqual(PACKAGES);
  });
});

describe("Prüfsummen", () => {
  it("lehnt doppelte, seltsame und fehlende Namen ab", () => {
    expect(() => checksumText([built[0], built[0]])).toThrow("Zwei Dateien");
    expect(() => checksumText([{ name: "a\nb", sha256: sha("a") }])).toThrow("Unerwarteter Dateiname");
    expect(() => checksumText([])).toThrow("keine Dateien");
  });
});

describe("Aufruf", () => {
  let dir;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "nachweis-"));
    mkdirSync(join(dir, "gebaut/linux"), { recursive: true });
    for (const name of PACKAGES) writeFileSync(join(dir, "gebaut/linux", name), name);
    writeFileSync(join(dir, "D_1_sbom.cdx.json"), "{}");
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  const args = (...more) => ["scripts/release-proof.mjs", join(dir, "gebaut"), join(dir, "D_1_sbom.cdx.json"), join(dir, "SHA256SUMS"), ...more];

  it("schreibt Pakete und Stückliste, sortiert nach Namen", () => {
    execFileSync(process.execPath, args());
    const lines = readFileSync(join(dir, "SHA256SUMS"), "utf8").trimEnd().split("\n");
    expect(lines).toHaveLength(PACKAGES.length + 1);
    expect(lines).toContain(`${sha("D.deb")}  D.deb`);
    expect(lines).toContain(`${sha("{}")}  D_1_sbom.cdx.json`);
    const names = lines.map((line) => line.slice(66));
    expect(names).toEqual([...names].sort());
  });

  it("schreibt nichts, wenn auf der Release-Seite Fremdes liegt", () => {
    writeFileSync(join(dir, "assets.json"), JSON.stringify([...assets, { name: "x.exe", digest: `sha256:${sha("x")}` }]));
    const out = spawnSync(process.execPath, args(join(dir, "assets.json")), { encoding: "utf8" });
    expect(out.status).toBe(1);
    expect(out.stderr).toContain("x.exe");
    expect(() => readFileSync(join(dir, "SHA256SUMS"))).toThrow();
  });
});

describe("Anleitung", () => {
  // Im Zertifikat steht das Repo als „DEVwerft“, und `gh` vergleicht den Workflow buchstabengenau.
  it("nennt den Workflow so, wie er im Nachweis steht", () => {
    const guide = readFileSync("docs/nachweise.md", "utf8");
    const workflows = [...guide.matchAll(/--signer-workflow (\S+)/g)].map((match) => match[1]);
    expect(workflows).toHaveLength(2);
    expect(new Set(workflows)).toEqual(new Set(["dalu951/DEVwerft/.github/workflows/release.yml"]));
  });
});
