import type { Unchecked } from "#lib/care";
import { t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/care/licenses (ADR-0131)
export interface PackageLicense {
  ecosystem: string;
  name: string;
  version: string;
  /** Angabe des Pakets, `null` ohne Angabe. */
  license: string | null;
  group: "fine" | "duties" | "unclear";
  /** Liegt das Paket auf diesem Rechner? */
  installed: boolean;
}

export interface Licenses {
  /** Zahl der Pakete, die höchstens Name und Lizenztext verlangen. */
  fine: number;
  duties: PackageLicense[];
  unclear: PackageLicense[];
  unchecked: Unchecked[];
}

export interface SavedTexts {
  found: number;
  missing: number;
}

export const licenses = {
  check: (repo: string) => invoke<Licenses>("care_licenses", { repo }),
  saveTexts: (repo: string, target: string) => invoke<SavedTexts>("care_license_texts_save", { repo, target }),
};

/** Kurzfassung. „In Ordnung“ steht hier nur, wenn wirklich alles geklärt ist. */
export function licenseSummary(found: Licenses): string {
  const { fine, duties, unclear, unchecked } = found;
  if (duties.length) return t("license.duties", { count: duties.length });
  if (unclear.length) return t("license.unclear", { count: unclear.length });
  if (unchecked.length) return t("license.partial");
  return t(fine ? "license.allFine" : "license.none");
}

export const licenseText = (entry: PackageLicense): string =>
  entry.license ?? t(entry.installed ? "license.notStated" : "license.notInstalled");

/** Hinweis vor dem Veröffentlichen, `null` wenn es nichts zu sagen gibt. */
export function licenseHint(found: Licenses): string | null {
  const parts = [];
  if (found.duties.length) parts.push(t("license.duties", { count: found.duties.length }));
  if (found.unclear.length) parts.push(t("license.unclear", { count: found.unclear.length }));
  return parts.length ? parts.map((part) => `${part}.`).join(" ") : null;
}
