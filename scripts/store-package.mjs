#!/usr/bin/env node
// Stellt den Inhalt des Pakets für den Microsoft Store zusammen (ADR-0054).
//
// Tauri baut kein MSIX. Dieses Skript legt App, Symbole und AppxManifest.xml in
// einen Ordner, `makeappx` macht daraus das Paket. Signiert wird es von Microsoft.
// Name und Herausgeber vergibt der Store beim Reservieren der App. Ohne sie
// entsteht ein Testpaket, das sich nicht einreichen lässt.
//
// Aufruf: node scripts/store-package.mjs <devwerft.exe> <zielordner>

import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const ICONS = ["StoreLogo.png", "Square44x44Logo.png", "Square150x150Logo.png"];

/** Steht genauso in `src-tauri/src/commands/system.rs`. */
export const AUTOSTART_TASK = "DevwerftAutostart";

/** Nur für Testpakete, passt zum Wegwerf-Zertifikat im Workflow. */
export const TEST_IDENTITY = { name: "DEVwerft.Test", publisher: "CN=DEVwerft Test", publisherName: "DEVwerft Test" };

const set = (value) => typeof value === "string" && value.trim() !== "";
const escape = (text) =>
  text.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&apos;" })[c]);

/** Kennung aus dem Partner Center: alle drei Werte oder keiner. */
export function storeIdentity(env) {
  const values = [env.STORE_IDENTITY_NAME, env.STORE_PUBLISHER, env.STORE_PUBLISHER_NAME];
  if (!values.some(set)) return { ...TEST_IDENTITY, test: true };
  if (!values.every(set)) {
    throw new Error("Für den Store braucht es STORE_IDENTITY_NAME, STORE_PUBLISHER und STORE_PUBLISHER_NAME. Etwas davon fehlt.");
  }
  const [name, publisher, publisherName] = values.map((value) => value.trim());
  if (!/^[A-Za-z0-9.-]{3,50}$/.test(name)) throw new Error(`STORE_IDENTITY_NAME ist ungültig: ${name}`);
  if (!publisher.startsWith("CN=")) throw new Error("STORE_PUBLISHER muss mit CN= beginnen, so wie im Partner Center.");
  return { name, publisher, publisherName, test: false };
}

/** `1.2.3` → `1.2.3.0`. Die vierte Stelle gehört dem Store und muss 0 sein. */
export function storeVersion(version) {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`Der Store nimmt nur Versionen wie 1.2.3, nicht ${version}.`);
  return `${version}.0`;
}

export function manifest(identity, version) {
  return `<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:desktop="http://schemas.microsoft.com/appx/manifest/desktop/windows10"
  xmlns:desktop6="http://schemas.microsoft.com/appx/manifest/desktop/windows10/6"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap10 desktop desktop6 rescap">
  <Identity Name="${escape(identity.name)}" Publisher="${escape(identity.publisher)}" Version="${storeVersion(version)}" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>DEVwerft</DisplayName>
    <PublisherDisplayName>${escape(identity.publisherName)}</PublisherDisplayName>
    <Logo>StoreLogo.png</Logo>
    <!-- Sonst landen Programme, die ein Agent installiert, unsichtbar im Ordner des Pakets. -->
    <desktop6:FileSystemWriteVirtualization>disabled</desktop6:FileSystemWriteVirtualization>
    <desktop6:RegistryWriteVirtualization>disabled</desktop6:RegistryWriteVirtualization>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources>
    <Resource Language="de-de" />
    <Resource Language="en-us" />
  </Resources>
  <Applications>
    <Application Id="App" Executable="devwerft.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="DEVwerft" Description="Von der Idee zur fertigen, gepflegten Software"
        BackgroundColor="transparent" Square150x150Logo="Square150x150Logo.png" Square44x44Logo="Square44x44Logo.png" />
      <Extensions>
        <desktop:Extension Category="windows.startupTask" Executable="devwerft.exe"
          EntryPoint="Windows.FullTrustApplication" uap10:Parameters="--hidden">
          <desktop:StartupTask TaskId="${AUTOSTART_TASK}" Enabled="false" DisplayName="DEVwerft" />
        </desktop:Extension>
      </Extensions>
    </Application>
  </Applications>
  <Capabilities>
    <Capability Name="internetClient" />
    <rescap:Capability Name="runFullTrust" />
    <rescap:Capability Name="unvirtualizedResources" />
    <DeviceCapability Name="microphone" />
  </Capabilities>
</Package>
`;
}

function main() {
  const [exe, target] = process.argv.slice(2);
  if (!exe || !target) {
    console.error("Aufruf: node scripts/store-package.mjs <devwerft.exe> <zielordner>");
    process.exit(2);
  }
  const root = fileURLToPath(new URL("..", import.meta.url));
  const { version } = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"));
  let identity;
  let xml;
  try {
    identity = storeIdentity(process.env);
    xml = manifest(identity, version);
  } catch (err) {
    console.error(`::error::${err.message}`);
    process.exit(1);
  }
  mkdirSync(target, { recursive: true });
  copyFileSync(exe, join(target, "devwerft.exe"));
  for (const icon of ICONS) copyFileSync(join(root, "src-tauri/icons", icon), join(target, icon));
  writeFileSync(join(target, "AppxManifest.xml"), xml);
  console.log(
    identity.test
      ? `Testpaket ${version}: Es fehlen die Kennungen aus dem Partner Center, einreichen lässt es sich so nicht.`
      : `Store-Paket ${version} für ${identity.name}`,
  );
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
