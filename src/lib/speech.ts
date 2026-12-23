import { invoke } from "@tauri-apps/api/core";
import { parseFileError } from "#lib/files";
import { formatNumber, i18n, t, type MessageKey } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus src-tauri/src/commands/speech.rs
export type SpokenLanguage = "de" | "en";
export type SpeechModelId = "small" | "large";

export interface SpeechStatus {
  supported: boolean;
  models: { id: SpeechModelId; size: number; installed: boolean }[];
  chosen: SpeechModelId | null;
  download: { model: SpeechModelId; running: boolean; done: number; error: string | null } | null;
}

export interface DictationProgress {
  seconds: number;
  /** Lautstärke von 0 bis 1. */
  level: number;
  ended: boolean;
  /** Fortschritt des Umwandelns, `null`: Es wird noch aufgenommen. */
  percent: number | null;
}

export const speechApi = {
  status: () => invoke<SpeechStatus>("speech_status"),
  install: (id: SpeechModelId) => invoke<void>("speech_install", { id }),
  stopInstall: () => invoke<void>("speech_install_stop"),
  choose: (id: SpeechModelId) => invoke<void>("speech_choose", { id }),
  remove: (id: SpeechModelId) => invoke<void>("speech_remove", { id }),
  openSource: () => invoke<void>("speech_open_source"),
  start: () => invoke<number>("speech_start"),
  progress: (id: number) => invoke<DictationProgress>("speech_progress", { id }),
  finish: (id: number, language: SpokenLanguage) => invoke<string>("speech_finish", { id, language }),
  cancel: (id: number) => invoke<void>("speech_cancel", { id }),
};

export const SPEECH_LANGUAGE_KEY = "devwerft.speech.language";

/** Zuletzt gewählte Sprache, sonst die der Oberfläche. */
export function spokenLanguage(): SpokenLanguage {
  const saved = globalThis.localStorage?.getItem(SPEECH_LANGUAGE_KEY);
  return saved === "de" || saved === "en" ? saved : i18n.locale;
}

export function rememberLanguage(language: SpokenLanguage): void {
  globalThis.localStorage?.setItem(SPEECH_LANGUAGE_KEY, language);
}

/** Der Satz zu einem Fehler in der Sprache der Oberfläche. `null`: selbst abgebrochen. */
export function speechError(err: unknown): string | null {
  const { code, message } = parseFileError(err);
  if (code === "stopped") return null;
  const key = `speech.error.${code}`;
  const text = t(key as MessageKey);
  return text === key ? message : text;
}

/** Setzt Diktiertes an die Schreibmarke, mit Leerzeichen, wo sie fehlen. */
export function insertAt(value: string, spoken: string, caret: number): { value: string; caret: number } {
  const at = Math.min(Math.max(caret, 0), value.length);
  const before = value.slice(0, at);
  const after = value.slice(at);
  const left = before && !/\s$/.test(before) ? " " : "";
  const right = after && !/^[\s.,;:!?)]/.test(after) ? " " : "";
  return { value: before + left + spoken + right + after, caret: at + left.length + spoken.length };
}

/** `75.4` → `1:15` */
export function clock(seconds: number): string {
  const whole = Math.floor(seconds);
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** Anteil für die Anzeige: Sprache liegt meist zwischen -50 und -15 Dezibel. */
export function meter(level: number): number {
  if (level <= 0) return 0;
  return Math.min(Math.max((20 * Math.log10(level) + 50) / 35, 0), 1);
}

export function megabytes(bytes: number): string {
  return formatNumber(Math.round(bytes / 1e6));
}
