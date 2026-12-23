import { invoke } from "@tauri-apps/api/core";
import type { HarnessKind } from "#lib/harness";
import type { Entry } from "#lib/history";
import { t, type Locale } from "#lib/i18n/index.svelte";

// In jeder freien Sitzung zurückgehen und abzweigen (ADR-0075). Spiegel der
// Rust-Typen aus crates/devwerft-core/src/checkpoint.rs.

export type Fate = "returns" | "changes" | "goes";

export interface Outlook {
  /** Bei sehr vielen Dateien nur die ersten. */
  files: { path: string; fate: Fate }[];
  total: number;
  /** Bleiben, wie sie jetzt sind. */
  untouched: string[];
  /** Commits seit dem Stand. Sie bleiben. */
  commits: number;
  /** Der Branch von damals, falls jetzt ein anderer gilt. */
  other_branch: string | null;
  /** Ein Produkt mit eigenen Daten, das „Mein Produkt“ besser zurückholt. */
  has_data: boolean;
}

export type ResetEntry = Extract<Entry, { type: "reset" }>;

/** Wohin es zurückgehen soll. `task`: vor diesen Auftrag, `null`: vor das letzte Zurücksetzen. */
export interface RewindTarget {
  checkpoint: string;
  task: string | null;
}

export const checkpointApi = {
  outlook: (historyId: string, checkpoint: string) => invoke<Outlook>("checkpoint_outlook", { historyId, checkpoint }),
  restore: (historyId: string, checkpoint: string) => invoke<ResetEntry>("checkpoint_restore", { historyId, checkpoint }),
  /** `discarded`: Die Dateien stehen schon wieder auf dem Stand. */
  branch: (historyId: string, checkpoint: string, discarded: boolean, language: Locale) =>
    invoke<{ project: string; harness: HarnessKind; brief: string }>("checkpoint_branch", {
      historyId,
      checkpoint,
      discarded,
      language,
    }),
};

export function resetText(task: string | null): string {
  return task === null ? t("rewind.wasUndone") : t("rewind.wasReset", { task });
}

/** Was vor dem Zurücksetzen gesagt werden muss, das Wichtigste zuerst. */
export function cautions(outlook: Outlook): string[] {
  if (outlook.total === 0) return [];
  const list: string[] = [];
  if (outlook.other_branch) list.push(t("rewind.otherBranch", { branch: outlook.other_branch }));
  if (outlook.has_data) list.push(t("rewind.hasData"));
  if (outlook.commits > 0) list.push(t("rewind.commits", { count: outlook.commits }));
  if (outlook.untouched.length > 0) {
    const names = outlook.untouched.slice(0, 3).join(", ");
    list.push(t("rewind.untouched", { names: outlook.untouched.length > 3 ? `${names} …` : names }));
  }
  return list;
}
