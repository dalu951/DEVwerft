import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { needsSignature, updateList, verify } from "./release-updates.mjs";

const TAURI = "node_modules/@tauri-apps/cli/tauri.js";
const FILES = ["D_1.2.3_amd64.AppImage", "D_1.2.3_amd64.deb", "D-1.2.3-1.x86_64.rpm", "D_1.2.3_x64_en-US.msi", "D_1.2.3_x64-setup.exe", "D_1.2.3_universal.app.tar.gz"];

// Unterschrieben wird mit demselben Werkzeug wie im Release, damit ein geändertes Format auffällt.
let dir, pubkey, otherPubkey;
const key = (name) => {
  execFileSync(process.execPath, [TAURI, "signer", "generate", "--ci", "-p", "geheim", "-w", join(dir, name)]);
  return readFileSync(join(dir, `${name}.pub`), "utf8");
};
const sign = (file, ...more) =>
  execFileSync(process.execPath, [TAURI, "signer", "sign", ...more, file], {
    env: { ...process.env, TAURI_SIGNING_PRIVATE_KEY: readFileSync(join(dir, "key"), "utf8"), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "geheim" },
  });

beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "updates-"));
  pubkey = key("key");
  otherPubkey = key("other");
  mkdirSync(join(dir, "pakete"));
  for (const name of [...FILES, "D_1.2.3_universal.dmg"]) writeFileSync(join(dir, "pakete", name), name);
  for (const name of FILES) sign(join(dir, "pakete", name), "--app-version", "1.2.3");
}, 60_000);
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const signature = (name) => readFileSync(join(dir, "pakete", `${name}.sig`), "utf8");

describe("Signatur prüfen", () => {
  it("nimmt eine echte Signatur mit passender Version an", () => {
    expect(verify(Buffer.from(FILES[0]), signature(FILES[0]), pubkey, "1.2.3")).toBeNull();
  });

  it("lehnt veränderte Pakete, fremde Schlüssel und andere Versionen ab", () => {
    expect(verify(Buffer.from("anders"), signature(FILES[0]), pubkey, "1.2.3")).toMatch("passt nicht zum Paket");
    expect(verify(Buffer.from(FILES[0]), signature(FILES[0]), otherPubkey, "1.2.3")).toMatch("anderen Schlüssel");
    expect(verify(Buffer.from(FILES[0]), signature(FILES[0]), pubkey, "1.2.4")).toMatch("Version 1.2.4");
  });

  it("lehnt eine nachträglich eingetragene Version ab", () => {
    const text = Buffer.from(signature(FILES[0]), "base64").toString("utf8").replace("version:1.2.3", "version:1.2.4");
    expect(verify(Buffer.from(FILES[0]), Buffer.from(text).toString("base64"), pubkey, "1.2.4")).toMatch("Versionsangabe");
  });

  it("lehnt eine Signatur ohne Version und Unlesbares ab", () => {
    const file = join(dir, "ohne.deb");
    writeFileSync(file, "ohne");
    sign(file);
    expect(verify(Buffer.from("ohne"), readFileSync(`${file}.sig`, "utf8"), pubkey, "1.2.3")).toMatch("Version 1.2.3");
    expect(verify(Buffer.from("ohne"), "", pubkey, "1.2.3")).toMatch("unlesbar");
  });
});

describe("Update-Liste", () => {
  it("nennt dieselben Ziele wie die Listen bisheriger Releases", () => {
    const signed = FILES.map((name) => ({ name, signature: `sig ${name}` }));
    const list = updateList(signed, { version: "1.2.3", notes: "Neu", tag: "v1.2.3", repo: "a/b", date: "2026-12-24T00:00:00.000Z" });
    expect(list).toMatchObject({ version: "1.2.3", notes: "Neu", pub_date: "2026-12-24T00:00:00.000Z" });
    // Stand latest.json von 0.1.1: Installierte Apps suchen nach genau diesen Namen.
    expect(Object.keys(list.platforms).sort()).toEqual([
      "darwin-aarch64", "darwin-aarch64-app", "darwin-universal", "darwin-universal-app", "darwin-x86_64", "darwin-x86_64-app",
      "linux-x86_64", "linux-x86_64-appimage", "linux-x86_64-deb", "linux-x86_64-rpm",
      "windows-x86_64", "windows-x86_64-msi", "windows-x86_64-nsis",
    ]);
    expect(list.platforms["windows-x86_64"]).toEqual(list.platforms["windows-x86_64-msi"]);
    expect(list.platforms["linux-x86_64"]).toEqual({
      signature: "sig D_1.2.3_amd64.AppImage",
      url: "https://github.com/a/b/releases/download/v1.2.3/D_1.2.3_amd64.AppImage",
    });
  });

  it("lehnt unbekannte und doppelte Pakete ab", () => {
    const options = { version: "1", notes: "", tag: "v1", repo: "a/b", date: "" };
    expect(() => updateList([{ name: "x.zip", signature: "" }], options)).toThrow("x.zip");
    expect(() => updateList([{ name: "a.deb", signature: "" }, { name: "b.deb", signature: "" }], options)).toThrow("b.deb");
  });

  it("das Abbild für macOS braucht keine Signatur", () => {
    expect(needsSignature("D.dmg")).toBe(false);
    expect(needsSignature("D.app.tar.gz")).toBe(true);
  });
});

describe("Aufruf", () => {
  const run = (folder, env = {}) =>
    spawnSync(process.execPath, ["scripts/release-updates.mjs", folder, "1.2.3"], {
      encoding: "utf8",
      env: { ...process.env, TAURI_UPDATER_PUBKEY: pubkey, RELEASE_REPO: "a/b", RELEASE_TAG: "", RELEASE_NOTES: "Neu", ...env },
    });

  it("schreibt latest.json neben die Pakete", () => {
    const out = run(join(dir, "pakete"));
    expect(out.stderr).toBe("");
    const list = JSON.parse(readFileSync(join(dir, "pakete/latest.json"), "utf8"));
    expect(list.platforms["linux-x86_64-deb"].signature).toBe(signature("D_1.2.3_amd64.deb"));
  });

  it("schreibt nichts, wenn eine Signatur fehlt", () => {
    const folder = join(dir, "fehlt");
    mkdirSync(folder);
    copyFileSync(join(dir, "pakete", FILES[1]), join(folder, FILES[1]));
    const out = run(folder);
    expect(out.status).toBe(1);
    expect(out.stderr).toContain(`${FILES[1]}: Die Signatur fehlt.`);
    expect(() => readFileSync(join(folder, "latest.json"))).toThrow();
  });

  it("bricht ohne Pakete ab", () => {
    mkdirSync(join(dir, "leer"));
    expect(run(join(dir, "leer")).status).toBe(1);
  });
});
