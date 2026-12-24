#!/usr/bin/env node
// Baut die Tauri-Konfiguration für einen Release-Build (ADR-0020).
//
// Alles, was nur Daniel hat (Schlüssel, Zertifikate), kommt als GitHub-Secret
// in die Umgebung. Dieses Skript entscheidet daraus, was signiert wird, und
// schreibt eine Zusatzkonfiguration, die `tauri build --config <datei>` über
// src-tauri/tauri.conf.json legt. Fehlt etwas, entsteht trotzdem ein Build,
// nur eben unsigniert bzw. ohne Updater, und die Zusammenfassung sagt warum.
//
// Aufruf: node scripts/release-config.mjs <ziel.json> [windows|macos|linux]

import { readFileSync, writeFileSync, appendFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const set = (value) => typeof value === "string" && value.trim() !== "";

/** Tag `v1.2.3` oder `1.2.3` → `1.2.3`. */
export function tagVersion(tag) {
  return tag.replace(/^refs\/tags\//, "").replace(/^v/, "");
}

/**
 * @param {Record<string, string | undefined>} env Umgebung (Secrets und Variablen)
 * @param {{ version: string }} base Inhalt von src-tauri/tauri.conf.json
 * @param {"windows" | "macos" | "linux"} platform
 */
export function releaseConfig(env, base, platform) {
  const config = {};
  const notes = [];
  const errors = [];

  if (set(env.RELEASE_TAG)) {
    const wanted = tagVersion(env.RELEASE_TAG);
    if (wanted !== base.version) {
      errors.push(
        `Tag ${env.RELEASE_TAG} passt nicht zur Version ${base.version} in src-tauri/tauri.conf.json. ` +
          "Erst die Version anheben (z. B. mit „Release vorbereiten“ in der Repo-Pflege), dann taggen.",
      );
    }
  }

  // Updater: privater Schlüssel signiert die Pakete, der öffentliche steckt in der App.
  // Das Skript erfährt nur, ob es den privaten gibt. Sein Inhalt geht allein an den Job `sign` (ADR-0097).
  const hasPrivate = env.SIGNING_KEY_PRESENT === "true";
  const hasPublic = set(env.TAURI_UPDATER_PUBKEY);
  if (hasPrivate && hasPublic) {
    let endpoint;
    if (set(env.UPDATER_ENDPOINT)) {
      endpoint = env.UPDATER_ENDPOINT.trim();
    } else if (set(env.RELEASE_REPO)) {
      const repo = env.RELEASE_REPO.trim();
      if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repo)) {
        errors.push(`RELEASE_REPO ist ungültig (erwartet owner/repo): ${repo}`);
      }
      endpoint = `https://github.com/${repo}/releases/latest/download/latest.json`;
    } else {
      errors.push("Für Auto-Updates fehlt RELEASE_REPO oder UPDATER_ENDPOINT.");
      endpoint = "";
    }
    if (endpoint && !endpoint.startsWith("https://")) {
      errors.push(`UPDATER_ENDPOINT muss mit https:// beginnen: ${endpoint}`);
    }
    config.bundle = { createUpdaterArtifacts: true };
    config.plugins = {
      updater: {
        pubkey: env.TAURI_UPDATER_PUBKEY.trim(),
        endpoints: endpoint ? [endpoint] : [],
        // Schützt vor einer manipulierten latest.json, die eine alte, echt signierte Version unterschiebt.
        requireSignedVersion: true,
        windows: { installMode: "passive" },
      },
    };
    notes.push(`Auto-Update: an (${endpoint || "unvollständig"})`);
  } else if (hasPrivate !== hasPublic) {
    errors.push(
      "Für Auto-Updates braucht es beide Secrets: TAURI_SIGNING_PRIVATE_KEY und TAURI_UPDATER_PUBKEY. Eines fehlt.",
    );
  } else {
    notes.push("Auto-Update: aus (Secrets TAURI_SIGNING_PRIVATE_KEY und TAURI_UPDATER_PUBKEY fehlen)");
  }

  if (platform === "windows") {
    const azure = [env.AZURE_SIGNING_ENDPOINT, env.AZURE_SIGNING_ACCOUNT, env.AZURE_CERT_PROFILE];
    if (azure.every(set) && set(env.AZURE_CLIENT_ID)) {
      const [endpoint, account, profile] = azure.map((v) => v.trim());
      if (!endpoint.startsWith("https://") || [endpoint, account, profile].some((v) => /[\s"'`$&|;<>]/.test(v))) {
        errors.push("Azure-Signing-Parameter enthalten ungültige Zeichen oder kein https://.");
      } else {
        config.bundle = {
          ...config.bundle,
          windows: { signCommand: `artifact-signing-cli -e "${endpoint}" -a "${account}" -c "${profile}" -d DEVwerft %1` },
        };
        notes.push("Windows: signiert mit Azure Artifact Signing");
      }
    } else if (set(env.WINDOWS_CERTIFICATE_THUMBPRINT)) {
      config.bundle = {
        ...config.bundle,
        windows: {
          certificateThumbprint: env.WINDOWS_CERTIFICATE_THUMBPRINT.trim(),
          digestAlgorithm: "sha256",
          timestampUrl: "http://timestamp.digicert.com",
        },
      };
      notes.push("Windows: signiert mit Zertifikat (.pfx)");
    } else {
      notes.push("Windows: unsigniert (SmartScreen warnt beim ersten Start)");
    }
  }

  if (platform === "macos") {
    if (set(env.APPLE_SIGNING_IDENTITY) && env.APPLE_SIGNING_IDENTITY.trim() !== "-") {
      const notarized = [env.APPLE_API_KEY, env.APPLE_API_ISSUER, env.APPLE_API_KEY_PATH].every(set);
      notes.push(`macOS: signiert (${env.APPLE_SIGNING_IDENTITY.trim()})${notarized ? " und notarisiert" : ", nicht notarisiert"}`);
    } else {
      // Ad-hoc, damit die App auf Apple Silicon überhaupt startet.
      config.bundle = { ...config.bundle, macOS: { signingIdentity: "-" } };
      notes.push("macOS: nur ad-hoc signiert (Gatekeeper fragt beim ersten Start)");
    }
  }

  if (platform === "linux") notes.push("Linux: AppImage, .deb und .rpm (Updates über das AppImage und .deb)");

  return { config, notes, errors };
}

function main() {
  const [target, platform = "linux"] = process.argv.slice(2);
  if (!target) {
    console.error("Aufruf: node scripts/release-config.mjs <ziel.json> [windows|macos|linux]");
    process.exit(2);
  }
  const root = new URL("..", import.meta.url);
  const base = JSON.parse(readFileSync(new URL("src-tauri/tauri.conf.json", root), "utf8"));
  const mobile = JSON.parse(readFileSync(new URL("mobile/src-tauri/tauri.conf.json", root), "utf8"));
  const { config, notes, errors } = releaseConfig(process.env, base, platform);
  if (set(process.env.RELEASE_TAG) && tagVersion(process.env.RELEASE_TAG) !== mobile.version) {
    notes.push(`Hinweis: mobile/src-tauri/tauri.conf.json hat Version ${mobile.version} (Desktop: ${base.version})`);
  }
  for (const note of notes) console.log(`• ${note}`);
  if (process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY, `### ${platform}\n${notes.map((n) => `- ${n}`).join("\n")}\n`);
  }
  if (errors.length) {
    for (const error of errors) console.error(`::error::${error}`);
    process.exit(1);
  }
  writeFileSync(target, JSON.stringify(config, null, 2));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
