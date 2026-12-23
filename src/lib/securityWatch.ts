import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { i18n, t, type MessageKey } from "#lib/i18n/index.svelte";
import type { SecretFinding, Unchecked, Vulnerability } from "#lib/care";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/care/watch und src-tauri/src/commands/security_watch.rs

export const WATCH_INTERVALS = [6, 12, 24, 168] as const;
export type WatchTrigger = "interval" | "new-advisories" | "manual";

export interface WatchSettings {
  enabled: boolean;
  interval_hours: number;
  notify: boolean;
  excluded: string[];
}

export interface EcosystemFeed {
  cursor: string;
  checked: number;
  last_new: number;
  truncated: boolean;
}

export interface Advisory {
  id: string;
  ecosystem: string;
  modified: string;
}

export interface FeedState {
  ecosystems: Record<string, EcosystemFeed>;
  recent: Advisory[];
  updated: number;
}

export interface CheckRecord {
  started: number;
  finished: number;
  trigger: WatchTrigger;
  ecosystems: string[];
  packages: number;
  /** Was sich nicht abgleichen ließ; leer bei Prüfungen aus älteren Versionen. */
  unchecked: Unchecked[];
  vulnerabilities: Vulnerability[];
  secrets: SecretFinding[];
  database: Record<string, string>;
  new_advisories: number;
  errors: string[];
}

export interface WatchProjectStatus {
  settings: WatchSettings;
  feed: FeedState;
  history: CheckRecord[];
  next_check: number | null;
  running: boolean;
  feed_running: boolean;
  paused: boolean;
  watched: boolean;
}

export interface FeedSyncResult {
  feed: FeedState;
  new_count: number;
  errors: [string, string][];
}

export function isProjectExcluded(settings: WatchSettings, repo: string): boolean {
  return settings.excluded.includes(repo);
}

/** Schaltet ein einzelnes Projekt in `excluded` um, ohne andere zu verändern. */
export function toggleProjectExcluded(settings: WatchSettings, repo: string, watch: boolean): WatchSettings {
  const without = settings.excluded.filter((p) => p !== repo);
  return { ...settings, excluded: watch ? without : [...without, repo] };
}

export function formatCursor(cursor: string): string {
  if (!cursor) return "–";
  const parsed = new Date(cursor);
  if (Number.isNaN(parsed.getTime())) return cursor;
  return parsed.toLocaleString(i18n.locale, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatWatchTime(unix: number): string {
  if (!unix) return "–";
  return new Date(unix * 1000).toLocaleString(i18n.locale, {
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function intervalLabel(hours: number): string {
  const key = `secwatch.interval.${hours}` as MessageKey;
  return t(key);
}

export function triggerLabel(trigger: WatchTrigger): string {
  return t(`secwatch.trigger.${trigger}` as MessageKey);
}

export function totalFindings(record: CheckRecord | null | undefined): number {
  if (!record) return 0;
  return record.vulnerabilities.length + record.secrets.length;
}

/** Ergebnis einer Prüfung: „sauber“ nur, wenn auch wirklich alles geprüft wurde. */
export function checkState(record: CheckRecord): "issues" | "partial" | "clean" {
  if (totalFindings(record) > 0 || record.errors.length > 0) return "issues";
  return record.unchecked.length > 0 ? "partial" : "clean";
}

export const securityWatch = {
  status: (repo: string) => invoke<WatchProjectStatus>("security_watch_status", { repo }),
  save: (repo: string, settings: WatchSettings) =>
    invoke<WatchProjectStatus>("security_watch_save", { repo, settings }),
  runNow: (repo: string) => invoke<WatchProjectStatus>("security_watch_run_now", { repo }),
  syncFeed: () => invoke<FeedSyncResult>("security_watch_sync_feed"),
  onChanged: (handler: (repo: string) => void): Promise<UnlistenFn> =>
    listen<string>("security-watch-changed", (e) => handler(e.payload)),
};
