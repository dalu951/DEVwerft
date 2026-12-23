import { readdirSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { AUTOSTART_TASK, manifest, storeIdentity, storeVersion, TEST_IDENTITY } from "./store-package.mjs";

const full = {
  STORE_IDENTITY_NAME: "12345Firma.DEVwerft",
  STORE_PUBLISHER: "CN=00000000-0000-0000-0000-000000000000",
  STORE_PUBLISHER_NAME: "Müller & Söhne",
};

describe("storeIdentity", () => {
  it("nimmt ohne Kennungen die Testwerte", () => {
    expect(storeIdentity({ STORE_PUBLISHER: " " })).toEqual({ ...TEST_IDENTITY, test: true });
  });

  it("übernimmt die Kennungen aus dem Partner Center", () => {
    expect(storeIdentity(full)).toMatchObject({ name: "12345Firma.DEVwerft", test: false });
  });

  it("lehnt halbe und falsche Angaben ab", () => {
    expect(() => storeIdentity({ ...full, STORE_PUBLISHER: "" })).toThrow("fehlt");
    expect(() => storeIdentity({ ...full, STORE_PUBLISHER: "Firma" })).toThrow("CN=");
    expect(() => storeIdentity({ ...full, STORE_IDENTITY_NAME: 'a"b' })).toThrow("ungültig");
  });
});

describe("storeVersion", () => {
  it("hängt die vierte Stelle an", () => {
    expect(storeVersion("0.1.1")).toBe("0.1.1.0");
  });

  it("lehnt Vorabversionen ab", () => {
    expect(() => storeVersion("0.2.0-beta.1")).toThrow("0.2.0-beta.1");
  });
});

describe("manifest", () => {
  const xml = manifest(storeIdentity(full), "0.1.1");

  it("meldet das Mikrofon fürs Diktieren an", () => {
    expect(xml).toContain('<DeviceCapability Name="microphone" />');
  });

  it("maskiert Sonderzeichen", () => {
    expect(xml).toContain("<PublisherDisplayName>Müller &amp; Söhne</PublisherDisplayName>");
  });

  it("startet nur auf Wunsch mit dem Rechner, dann im Hintergrund", () => {
    expect(xml).toContain('uap10:Parameters="--hidden"');
    expect(xml).toContain(`TaskId="${AUTOSTART_TASK}" Enabled="false"`);
  });

  it("nennt den Autostart wie die App", () => {
    const rust = readFileSync(new URL("../src-tauri/src/commands/system.rs", import.meta.url), "utf8");
    expect(rust).toContain(`AUTOSTART_TASK: &str = "${AUTOSTART_TASK}"`);
  });

  it("Meldungen und Autostart laufen nur über system.rs, sonst fehlen sie im Store-Paket", () => {
    const dir = new URL("../src-tauri/src/commands/", import.meta.url);
    const direct = readdirSync(dir).filter(
      (file) => file !== "system.rs" && /\.notification\(\)|\.autolaunch\(\)/.test(readFileSync(new URL(file, dir), "utf8")),
    );
    expect(direct).toEqual([]);
  });
});
