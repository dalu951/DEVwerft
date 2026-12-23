// Zeitlimit je Prüfung. Spiegel von crates/devwerft-core/src/flow/limit.rs.
import { invoke } from "@tauri-apps/api/core";

export const MIN_MINUTES = 1;
export const MAX_MINUTES = 240;

export interface CheckLimit {
  minutes: number;
}

export const checkLimitApi = {
  get: () => invoke<CheckLimit>("check_limit_get"),
  save: (minutes: number) => invoke<void>("check_limit_save", { limit: { minutes } }),
};

/** Ganze Minuten im erlaubten Bereich, sonst `null`. */
export function readMinutes(text: string): number | null {
  const value = text.trim();
  if (!/^\d+$/.test(value)) return null;
  const minutes = Number(value);
  return minutes >= MIN_MINUTES && minutes <= MAX_MINUTES ? minutes : null;
}
