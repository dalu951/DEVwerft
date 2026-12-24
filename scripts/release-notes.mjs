#!/usr/bin/env node
// Baut den Text der Release-Seite: Abschnitt der Version aus CHANGELOG.md,
// dazu welche Datei zu welchem System gehört und was (nicht) signiert ist.
//
// Aufruf: node scripts/release-notes.mjs <tag> <ziel.md>
// Umgebung: WINDOWS_SIGNED, MACOS_SIGNED, UPDATER = "true", wenn die Secrets da sind.

import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { tagVersion } from "./release-config.mjs";

const GUIDE = "https://github.com/dalu951/devwerft/blob/main/docs/nachweise.md";

/** Text unter `## [1.2.3]`, ohne die Überschrift. `null`, wenn es den Abschnitt nicht gibt. */
export function changelogSection(changelog, version) {
  const lines = changelog.replace(/\r\n/g, "\n").split("\n");
  const start = lines.findIndex((line) => line.startsWith(`## [${version}]`));
  if (start < 0) return null;
  const length = lines.slice(start + 1).findIndex((line) => line.startsWith("## "));
  return lines
    .slice(start + 1, length < 0 ? undefined : start + 1 + length)
    .join("\n")
    .trim();
}

/** Hinweise zur Installation, deutsch und englisch, passend zur Signierung. */
export function installNotes(env) {
  const yes = (name) => env[name] === "true";
  const de = [
    "- **Windows:** Datei mit `-setup.exe`",
    "- **macOS:** Datei mit `.dmg` (Apple-Chip und Intel)",
    "- **Linux:** `.deb` für Ubuntu und Debian, `.rpm` für Fedora und openSUSE, sonst `.AppImage`",
  ];
  const en = [
    "- **Windows:** the file ending in `-setup.exe`",
    "- **macOS:** the `.dmg` file (Apple silicon and Intel)",
    "- **Linux:** `.deb` for Ubuntu and Debian, `.rpm` for Fedora and openSUSE, otherwise `.AppImage`",
  ];
  const unsigned = [!yes("WINDOWS_SIGNED") && "Windows", !yes("MACOS_SIGNED") && "macOS"].filter(Boolean);
  if (unsigned.length) {
    de.push("", `Diese Version ist unter ${unsigned.join(" und ")} nicht mit einem Herstellerzertifikat signiert. Dein System warnt deshalb beim ersten Start. Was dann zu tun ist, steht im Handbuch im ersten Kapitel.`);
    en.push("", `This version is not signed with a publisher certificate on ${unsigned.join(" and ")}, so your system warns you on first start. The first chapter of the handbook explains what to do.`);
  }
  if (!yes("UPDATER")) {
    de.push("", "Diese Version sucht nicht selbst nach Updates. Neue Versionen lädst du hier herunter.");
    en.push("", "This version does not look for updates by itself. Download new versions here.");
  }
  de.push("", `Ob deine Datei wirklich von hier stammt, prüfst du mit den beiliegenden Nachweisen: [Anleitung](${GUIDE}).`);
  en.push("", `To check that your file really comes from here, use the attached proofs: [guide](${GUIDE}#english).`);
  return ["## Installieren", "", ...de, "", "## Install", "", ...en].join("\n");
}

export function releaseNotes(changelog, tag, env) {
  const section = changelogSection(changelog, tagVersion(tag));
  if (!section) throw new Error(`CHANGELOG.md hat keinen Abschnitt für ${tag}. Erst den Abschnitt ergänzen, dann taggen.`);
  return `${section}\n\n${installNotes(env)}\n`;
}

function main() {
  const [tag, target] = process.argv.slice(2);
  if (!tag || !target) {
    console.error("Aufruf: node scripts/release-notes.mjs <tag> <ziel.md>");
    process.exit(2);
  }
  try {
    writeFileSync(target, releaseNotes(readFileSync(new URL("../CHANGELOG.md", import.meta.url), "utf8"), tag, process.env));
  } catch (error) {
    console.error(`::error::${error.message}`);
    process.exit(1);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
