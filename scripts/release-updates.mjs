#!/usr/bin/env node
// Prüft die Signaturen der Update-Pakete und schreibt daraus latest.json (ADR-0097).
// Die App liest die Liste, lädt das Paket für ihr System und prüft dieselbe Signatur.
//
// Aufruf: node scripts/release-updates.mjs <pakete/> <version>
// Umgebung: TAURI_UPDATER_PUBKEY, RELEASE_REPO, RELEASE_NOTES, RELEASE_TAG (leer im Probelauf)

import { createHash, createPublicKey, verify as verifyEd25519 } from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Unter welchen Namen die App ein Paket sucht. `{os}-{arch}` ohne Paketart ist der
 * Ersatz, wenn die App ihre Paketart nicht kennt.
 */
const TARGETS = [
  [".AppImage", ["linux-x86_64", "linux-x86_64-appimage"]],
  [".deb", ["linux-x86_64-deb"]],
  [".rpm", ["linux-x86_64-rpm"]],
  [".msi", ["windows-x86_64", "windows-x86_64-msi"]],
  ["-setup.exe", ["windows-x86_64-nsis"]],
  [".app.tar.gz", ["aarch64", "x86_64", "universal"].flatMap((arch) => [`darwin-${arch}`, `darwin-${arch}-app`])],
];

/** Alles außer dem Abbild für macOS: Das lädt man nur von Hand. */
export const needsSignature = (name) => !name.endsWith(".dmg");

const lines = (base64) => Buffer.from(base64.trim(), "base64").toString("utf8").split("\n");

/** Öffentlicher Schlüssel im Format von minisign: 2 Byte Verfahren, 8 Byte Kennung, 32 Byte Ed25519. */
function readKey(pubkey) {
  const raw = Buffer.from(lines(pubkey)[1] ?? "", "base64");
  if (raw.length !== 42) throw new Error("TAURI_UPDATER_PUBKEY ist kein öffentlicher Schlüssel.");
  const key = createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: raw.subarray(10).toString("base64url") }, format: "jwk" });
  return { id: raw.subarray(2, 10), key };
}

/**
 * Prüft wie die App: Schlüssel, Inhalt und die mitunterschriebene Version.
 *
 * @param {Buffer} content Inhalt des Pakets
 * @param {string} signature Inhalt der .sig-Datei
 * @returns {string | null} was nicht stimmt
 */
export function verify(content, signature, pubkey, version) {
  const { id, key } = readKey(pubkey);
  const [, main = "", comment = "", global = ""] = lines(signature);
  const raw = Buffer.from(main, "base64");
  const trusted = comment.replace(/^trusted comment: /, "");
  // „ED“ heißt: Unterschrieben ist die Prüfsumme (BLAKE2b) des Pakets.
  if (raw.length !== 74 || raw.toString("latin1", 0, 2) !== "ED" || trusted === comment) return "Die Signatur ist unlesbar.";
  if (!raw.subarray(2, 10).equals(id)) return "Die Signatur stammt von einem anderen Schlüssel als dem in der App.";
  const signed = raw.subarray(10);
  if (!verifyEd25519(null, createHash("blake2b512").update(content).digest(), key, signed)) return "Die Signatur passt nicht zum Paket.";
  if (!verifyEd25519(null, Buffer.concat([signed, Buffer.from(trusted)]), key, Buffer.from(global, "base64"))) {
    return "Die Versionsangabe der Signatur wurde verändert.";
  }
  if (!trusted.split("\t").includes(`version:${version}`)) return `Die Signatur gilt nicht für Version ${version}.`;
  return null;
}

/** @param {{ name: string, signature: string }[]} signed */
export function updateList(signed, { version, notes, tag, repo, date }) {
  const platforms = {};
  for (const { name, signature } of signed) {
    const targets = TARGETS.find(([end]) => name.endsWith(end))?.[1];
    if (!targets) throw new Error(`Für ${name} ist kein System hinterlegt.`);
    for (const target of targets) {
      if (platforms[target]) throw new Error(`${name} ist schon das zweite Paket für ${target}.`);
      platforms[target] = { signature, url: `https://github.com/${repo}/releases/download/${tag}/${encodeURIComponent(name)}` };
    }
  }
  return { version, notes, pub_date: date, platforms };
}

function main() {
  const [folder, version] = process.argv.slice(2);
  if (!folder || !version) {
    console.error("Aufruf: node scripts/release-updates.mjs <pakete/> <version>");
    process.exit(2);
  }
  const { TAURI_UPDATER_PUBKEY: pubkey = "", RELEASE_REPO: repo, RELEASE_NOTES: notes = "", RELEASE_TAG: tag } = process.env;
  const names = readdirSync(folder)
    .filter((name) => needsSignature(name) && !name.endsWith(".sig") && name !== "latest.json")
    .sort();
  if (!names.length) throw new Error("Es gibt keine Pakete für Updates.");
  const signed = [];
  let failed = false;
  for (const name of names) {
    const path = join(folder, name);
    const signature = existsSync(`${path}.sig`) ? readFileSync(`${path}.sig`, "utf8") : null;
    const problem = signature === null ? "Die Signatur fehlt." : verify(readFileSync(path), signature, pubkey, version);
    if (problem) {
      failed = true;
      console.error(`::error::${name}: ${problem}`);
    } else {
      signed.push({ name, signature });
      console.log(`✓ ${name}: Signatur gültig für Version ${version}`);
    }
  }
  if (failed) process.exit(1);
  const list = updateList(signed, { version, notes, tag: tag || `v${version}`, repo, date: new Date().toISOString() });
  writeFileSync(join(folder, "latest.json"), JSON.stringify(list, null, 2));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    main();
  } catch (error) {
    console.error(`::error::${error.message}`);
    process.exit(1);
  }
}
