import { test } from "vitest";
import assert from "node:assert/strict";
import { releaseConfig, tagVersion } from "./release-config.mjs";

const base = { version: "0.2.0" };
const keys = { SIGNING_KEY_PRESENT: "true", TAURI_UPDATER_PUBKEY: "öffentlich", RELEASE_REPO: "dalu951/devwerft" };

test("Tag ohne v-Präfix und mit refs/tags", () => {
  assert.equal(tagVersion("v1.2.3"), "1.2.3");
  assert.equal(tagVersion("refs/tags/v1.2.3"), "1.2.3");
  assert.equal(tagVersion("1.2.3"), "1.2.3");
});

test("Tag muss zur App-Version passen", () => {
  assert.equal(releaseConfig({ RELEASE_TAG: "v0.2.0" }, base, "linux").errors.length, 0);
  const { errors } = releaseConfig({ RELEASE_TAG: "v0.3.0" }, base, "linux");
  assert.match(errors[0], /passt nicht zur Version 0\.2\.0/);
});

test("ohne Secrets: Build läuft, aber ohne Updater und unsigniert", () => {
  const { config, errors, notes } = releaseConfig({}, base, "windows");
  assert.deepEqual(errors, []);
  assert.equal(config.plugins, undefined);
  assert.equal(config.bundle, undefined);
  assert.ok(notes.some((n) => n.startsWith("Auto-Update: aus")));
  assert.ok(notes.some((n) => n.startsWith("Windows: unsigniert")));
});

test("mit beiden Schlüsseln: Updater mit GitHub-Adresse und Versionsbindung", () => {
  const { config, errors } = releaseConfig(keys, base, "linux");
  assert.deepEqual(errors, []);
  assert.equal(config.bundle.createUpdaterArtifacts, true);
  assert.deepEqual(config.plugins.updater.endpoints, [
    "https://github.com/dalu951/devwerft/releases/latest/download/latest.json",
  ]);
  assert.equal(config.plugins.updater.pubkey, "öffentlich");
  assert.equal(config.plugins.updater.requireSignedVersion, true);
});

test("eigene Update-Adresse muss https sein", () => {
  const ok = releaseConfig({ ...keys, UPDATER_ENDPOINT: "https://updates.example.org/latest.json" }, base, "linux");
  assert.deepEqual(ok.config.plugins.updater.endpoints, ["https://updates.example.org/latest.json"]);
  const bad = releaseConfig({ ...keys, UPDATER_ENDPOINT: "http://updates.example.org/latest.json" }, base, "linux");
  assert.match(bad.errors[0], /https/);
});

test("nur ein Updater-Schlüssel ist ein Fehler", () => {
  const { errors } = releaseConfig({ SIGNING_KEY_PRESENT: "true" }, base, "linux");
  assert.match(errors[0], /beide Secrets/);
});

test("ohne privaten Schlüssel meldet GitHub „false“, das zählt als fehlend", () => {
  const { errors } = releaseConfig({ ...keys, SIGNING_KEY_PRESENT: "false" }, base, "linux");
  assert.match(errors[0], /beide Secrets/);
  assert.deepEqual(releaseConfig({ SIGNING_KEY_PRESENT: "false", TAURI_UPDATER_PUBKEY: "" }, base, "linux").errors, []);
});

test("Windows mit Azure Artifact Signing", () => {
  const env = {
    ...keys,
    AZURE_CLIENT_ID: "id",
    AZURE_SIGNING_ENDPOINT: "https://weu.codesigning.azure.net",
    AZURE_SIGNING_ACCOUNT: "konto",
    AZURE_CERT_PROFILE: "profil",
  };
  const { config } = releaseConfig(env, base, "windows");
  assert.equal(config.bundle.createUpdaterArtifacts, true, "Updater bleibt an");
  assert.equal(
    config.bundle.windows.signCommand,
    'artifact-signing-cli -e "https://weu.codesigning.azure.net" -a "konto" -c "profil" -d DEVwerft %1',
  );
});

test("Windows mit .pfx-Zertifikat", () => {
  const { config, notes } = releaseConfig({ WINDOWS_CERTIFICATE_THUMBPRINT: "ABC123" }, base, "windows");
  assert.equal(config.bundle.windows.certificateThumbprint, "ABC123");
  assert.equal(config.bundle.windows.digestAlgorithm, "sha256");
  assert.ok(notes.includes("Windows: signiert mit Zertifikat (.pfx)"));
});

test("macOS ohne Zertifikat wird ad-hoc signiert", () => {
  const { config } = releaseConfig({}, base, "macos");
  assert.equal(config.bundle.macOS.signingIdentity, "-");
});

test("macOS mit Zertifikat und API-Schlüssel wird notarisiert", () => {
  const env = {
    APPLE_SIGNING_IDENTITY: "Developer ID Application: Daniel (TEAM123)",
    APPLE_API_KEY: "K",
    APPLE_API_ISSUER: "I",
    APPLE_API_KEY_PATH: "/tmp/k.p8",
  };
  const { config, notes } = releaseConfig(env, base, "macos");
  assert.equal(config.bundle, undefined, "Identität kommt aus der Umgebung");
  assert.ok(notes[1].endsWith("und notarisiert"));
});

test("andere Plattformen bekommen keine Windows- oder macOS-Einstellungen", () => {
  const { config } = releaseConfig({ WINDOWS_CERTIFICATE_THUMBPRINT: "ABC" }, base, "linux");
  assert.equal(config.bundle, undefined);
});

test("fehlendes oder ungültiges RELEASE_REPO ohne UPDATER_ENDPOINT meldet Fehler", () => {
  const missing = releaseConfig({ SIGNING_KEY_PRESENT: "true", TAURI_UPDATER_PUBKEY: "p" }, base, "linux");
  assert.ok(missing.errors.some((e) => /RELEASE_REPO/.test(e)));
  const invalid = releaseConfig(
    { SIGNING_KEY_PRESENT: "true", TAURI_UPDATER_PUBKEY: "p", RELEASE_REPO: "kein-repo" },
    base,
    "linux",
  );
  assert.ok(invalid.errors.some((e) => /ungültig/.test(e)));
});

test("unsichere Zeichen in Azure-Signing-Parametern werden abgelehnt", () => {
  const env = {
    ...keys,
    AZURE_CLIENT_ID: "id",
    AZURE_SIGNING_ENDPOINT: "https://weu.codesigning.azure.net",
    AZURE_SIGNING_ACCOUNT: "konto;rm -rf /",
    AZURE_CERT_PROFILE: "profil",
  };
  const { errors } = releaseConfig(env, base, "windows");
  assert.ok(errors.some((e) => /ungültige Zeichen/.test(e)));
});
