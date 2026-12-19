import { invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus src-tauri/src/commands/updates.rs
export interface AvailableUpdate {
  version: string;
  notes: string | null;
  date: string | null;
}

export interface UpdateCheck {
  /** false in Builds ohne Updater-Schlüssel (Entwicklung, eigene Builds). */
  configured: boolean;
  current: string;
  available: AvailableUpdate | null;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
  installing: boolean;
}

export const updatesApi = {
  check: () => invoke<UpdateCheck>("updates_check"),
  progress: () => invoke<UpdateProgress>("updates_progress"),
  install: () => invoke<void>("updates_install"),
};

const AUTO_KEY = "devwerft.updates.auto";
const SKIPPED_KEY = "devwerft.updates.skipped";

/** Automatische Suche ist an, bis sie jemand ausschaltet. */
export function autoCheckEnabled(): boolean {
  return localStorage.getItem(AUTO_KEY) !== "off";
}

export function setAutoCheck(on: boolean) {
  localStorage.setItem(AUTO_KEY, on ? "on" : "off");
}

/** Eine Version, die jemand mit „Später“ weggeklickt hat, meldet die automatische Suche nicht erneut. */
export function skippedVersion(): string | null {
  return localStorage.getItem(SKIPPED_KEY);
}

export function skipVersion(version: string) {
  localStorage.setItem(SKIPPED_KEY, version);
}

export function percent(progress: UpdateProgress): number | null {
  if (!progress.total) return null;
  return Math.min(100, Math.round((progress.downloaded / progress.total) * 100));
}

/** „2026-12-19“ → „19.12.2026“ */
export function germanDate(iso: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  return match ? `${match[3]}.${match[2]}.${match[1]}` : iso;
}
