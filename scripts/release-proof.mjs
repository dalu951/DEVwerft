#!/usr/bin/env node
// Prüfsummen für ein Release (ADR-0092). Die Summen kommen aus den Dateien, die
// die Bau-Jobs abgelegt haben, die Namen von der Release-Seite. Liegt dort eine
// Datei, die keiner der Jobs gebaut hat, bricht der Lauf ab und nichts erscheint.
//
// Aufruf: node scripts/release-proof.mjs <gebaut/> <stückliste> <ziel> [assets.json]
// assets.json ist die Antwort von /releases/{id}/assets. Ohne sie (Probelauf)
// gelten die Namen der gebauten Dateien.

import { createHash } from "node:crypto";
import { createReadStream, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

/** Schreibt die Release-Aktion selbst. Geschützt sind die Pakete darin durch ihre eigene Signatur. */
const UPDATE_LIST = "latest.json";
/** Ohne diese Pakete ist ein Release unvollständig. */
const EXPECTED = ["-setup.exe", ".msi", ".dmg", ".app.tar.gz", ".AppImage", ".deb", ".rpm"];

/**
 * @param {{ name: string, sha256: string }[]} built Dateien der Bau-Jobs
 * @param {{ name: string, digest?: string | null }[]} assets Dateien auf der Release-Seite
 * @param {string[]} proofs Nachweise eines früheren Anlaufs, die gleich ersetzt werden
 */
export function matchAssets(built, assets, proofs) {
  const known = new Set(built.map((file) => file.sha256));
  const files = [];
  const errors = [];
  for (const { name, digest } of assets) {
    if (name === UPDATE_LIST || proofs.includes(name)) continue;
    const sha256 = /^sha256:([0-9a-f]{64})$/.exec(digest ?? "")?.[1];
    if (!sha256) errors.push(`GitHub nennt keine Prüfsumme für ${name}.`);
    else if (!known.has(sha256)) errors.push(`${name} auf der Release-Seite stammt nicht aus diesem Lauf.`);
    else files.push({ name, sha256 });
  }
  for (const end of EXPECTED) {
    if (!assets.some((asset) => asset.name.endsWith(end))) errors.push(`Auf der Release-Seite fehlt ein Paket mit ${end}.`);
  }
  return { files, errors };
}

/** Format von `sha256sum`, nach Namen sortiert. */
export function checksumText(files) {
  const names = files.map((file) => file.name);
  const twice = names.find((name, i) => names.indexOf(name) !== i);
  if (twice) throw new Error(`Zwei Dateien heißen ${twice}.`);
  const odd = names.find((name) => !/^[\w.+-]+$/.test(name));
  if (odd !== undefined) throw new Error(`Unerwarteter Dateiname: ${JSON.stringify(odd)}`);
  if (!files.length) throw new Error("Es gibt keine Dateien für die Prüfsummen.");
  return [...files]
    .sort((a, b) => (a.name < b.name ? -1 : 1))
    .map(({ name, sha256 }) => `${sha256}  ${name}\n`)
    .join("");
}

async function digest(path) {
  const hash = createHash("sha256");
  await pipeline(createReadStream(path), hash);
  return { name: basename(path), sha256: hash.digest("hex") };
}

async function main() {
  const [folder, bom, target, assetsFile] = process.argv.slice(2);
  if (!folder || !bom || !target) {
    console.error("Aufruf: node scripts/release-proof.mjs <gebaut/> <stückliste> <ziel> [assets.json]");
    process.exit(2);
  }
  const paths = readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name));
  const built = await Promise.all(paths.map(digest));
  let files = built;
  if (assetsFile) {
    const assets = JSON.parse(readFileSync(assetsFile, "utf8"));
    const proofs = [basename(bom), basename(target), basename(bom).replace(/_sbom\.cdx\.json$/, "_provenance.sigstore.json")];
    const matched = matchAssets(built, assets, proofs);
    if (matched.errors.length) {
      for (const error of matched.errors) console.error(`::error::${error}`);
      process.exit(1);
    }
    files = matched.files;
  }
  const text = checksumText([...files, await digest(bom)]);
  writeFileSync(target, text);
  console.log(text);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((error) => {
    console.error(`::error::${error.message}`);
    process.exit(1);
  });
}
