// Angefangenes aus Baukästen übernehmen (ADR-0127). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/takeover und src-tauri/src/commands/takeover.rs.
import { t } from "#lib/i18n/index.svelte";
import { invoke } from "#lib/tauri";

export type Builder = "lovable" | "bolt" | "base44" | "firebase-studio";

export type Tie = "supabase" | "supabase-functions" | "firebase" | "base44" | "lovable-cloud" | "gemini" | "stripe" | "database";

export interface Found {
  builder: Builder | null;
  /** Es gibt etwas zu starten. */
  starts: boolean;
  /** Fremde Dienste, an denen das Produkt weiter hängt. */
  ties: Tie[];
  /** Namen der Angaben, die der Code verlangt und die fehlen. */
  missing: string[];
  /** Dateien mit Einstellungen, die nur auf diesem Rechner bleiben. */
  kept: string[];
}

export type From = "zip" | "folder" | "git";

export interface Brought {
  path: string;
  found: Found;
}

export const takeoverApi = {
  bring: (from: From, where: string, parent: string, name: string) =>
    invoke<Brought>("takeover_bring", { source: from === "git" ? { from, url: where } : { from, path: where }, parent, name }),
  look: (project: string) => invoke<Found | null>("takeover_look", { project }),
};

export const BUILDERS: Record<Builder, string> = {
  lovable: "Lovable",
  bolt: "Bolt",
  base44: "Base44",
  "firebase-studio": "Firebase Studio",
};

/** Name für die Kopie aus Datei, Ordner oder Adresse. */
export function nameFrom(where: string): string {
  const last = where.trim().replace(/[/\\]+$/, "").split(/[/\\:]/).pop() ?? "";
  const words = last
    .replace(/\.(zip|git)$/i, "")
    // „mein-buch-main“ aus GitHub, „project (3)“ vom zweiten Download.
    .replace(/-(main|master)$/i, "")
    .replace(/\s*\(\d+\)$/, "")
    .replace(/[<>:"|?*_-]+/g, " ")
    .trim()
    .slice(0, 40)
    .replace(/[.\s]+$/, "");
  return words ? words[0].toUpperCase() + words.slice(1) : "";
}

export function foundTitle({ builder }: Found): string {
  return builder ? t("takeover.found", { name: BUILDERS[builder] }) : t("takeover.foundOther");
}
