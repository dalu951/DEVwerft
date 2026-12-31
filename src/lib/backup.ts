import { invoke } from "#lib/tauri";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { LOCALE_KEY } from "#lib/i18n/core";
import { i18n } from "#lib/i18n/index.svelte";
import { ONBOARDING_KEY } from "#lib/onboarding.svelte";
import { DEFAULT_AGENT_KEY, DEFAULT_AUTONOMY_KEY, PARENT_KEY, SIMPLE_KEY } from "#lib/prefs.svelte";
import { THEME_KEY } from "#lib/theme.svelte";
import type { ProjectView } from "#lib/projects.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/backup und src-tauri/src/commands/backup.rs

export type Interval = "hourly" | "daily";

export interface Mirror {
  id: string;
  account_id: string;
  repo: string;
  url: string;
  enabled: boolean;
  last_try: number;
  last_ok: number | null;
  error: string | null;
  conflicts: string[];
}

export interface ProjectState {
  name: string;
  path: string;
  missing: boolean;
  excluded: boolean;
  last_try: number;
  last_ok: number | null;
  error: string | null;
  mirrors: Mirror[];
  rehearsal: Rehearsal;
}

/** Letzte Probe des Rückwegs (ADR-0132). */
export interface Rehearsal {
  last_try: number;
  last_ok: number | null;
  error: string | null;
  /** Wann zuletzt eine beschädigte Sicherung ersetzt wurde. */
  replaced: number | null;
}

export interface Stand {
  time: number;
  branch: string | null;
  summary: string;
  skipped: string[];
  partial: boolean;
  /** Die Einträge des Produkts sind enthalten. */
  data: boolean;
}

export interface SavedProject {
  dir: string;
  name: string;
  path: string;
  stands: Stand[];
  bytes: number;
  encrypted: boolean;
  /** Beiseitegelegt, weil eine Probe sie als beschädigt erkannt hat. */
  damaged: boolean;
}

export interface BackupOverview {
  enabled: boolean;
  interval: Interval;
  folder: string;
  custom_folder: boolean;
  app_data_folder: string;
  same_drive: boolean;
  protected: boolean;
  key_missing: boolean;
  /** Geschützte Sicherungen, für die erst das Passwort fehlt. */
  locked: number;
  /** Trotz Schutz noch offen lesbar. */
  unsealed: number;
  sealing: boolean;
  problem: string | null;
  projects: ProjectState[];
  saved: SavedProject[];
  running: string[];
  mirrors_paused: boolean;
}

export type Health = "ok" | "old" | "never" | "error" | "excluded" | "off";

/** Ab so vielen Sekunden ohne gelungene Sicherung gilt sie als veraltet. */
const OLD_AFTER = 3 * 86_400;

export function health(
  project: Pick<ProjectState, "excluded" | "error" | "last_ok">,
  enabled: boolean,
  now = Date.now() / 1000,
): Health {
  if (project.excluded) return "excluded";
  if (project.error) return "error";
  if (project.last_ok === null) return enabled ? "never" : "off";
  if (now - project.last_ok > OLD_AFTER) return "old";
  return enabled ? "ok" : "off";
}

export type MirrorHealth = "ok" | "error" | "conflict" | "paused" | "waiting";

export function mirrorHealth(mirror: Pick<Mirror, "enabled" | "error" | "conflicts" | "last_ok">): MirrorHealth {
  if (!mirror.enabled) return "paused";
  if (mirror.error) return "error";
  if (mirror.conflicts.length) return "conflict";
  return mirror.last_ok === null ? "waiting" : "ok";
}

export const badge: Record<Health | MirrorHealth, string> = {
  ok: "ui-ok",
  old: "ui-warn",
  never: "ui-neutral",
  error: "ui-err",
  excluded: "ui-neutral",
  off: "ui-neutral",
  conflict: "ui-warn",
  paused: "ui-neutral",
  waiting: "ui-neutral",
};

/** So lang muss ein Passwort sein, wie `MIN_PASSWORD` im Kern. */
export const MIN_PASSWORD = 10;

export type PasswordProblem = "short" | "different" | "unconfirmed";

/** Was dem neuen Passwort noch fehlt, oder `null`. */
export function passwordProblem(password: string, again: string, understood: boolean): PasswordProblem | null {
  if ([...password].length < MIN_PASSWORD) return "short";
  if (password !== again) return "different";
  return understood ? null : "unconfirmed";
}

/** Alle Sicherungen eines Projekts: die laufende zuerst, dann ältere und beiseitegelegte. */
export function savedOf(overview: Pick<BackupOverview, "saved" | "protected">, path: string): SavedProject[] {
  const rank = (s: SavedProject) => (s.damaged ? 2 : s.encrypted === overview.protected ? 0 : 1);
  return overview.saved.filter((s) => s.path === path).sort((a, b) => rank(a) - rank(b));
}

/** Sicherungen, zu denen es kein Projekt in der Liste mehr gibt. */
export function orphans(overview: Pick<BackupOverview, "saved" | "projects">): SavedProject[] {
  const known = new Set(overview.projects.filter((p) => !p.missing).map((p) => p.path));
  return overview.saved.filter((s) => !known.has(s.path) && s.stands.length > 0);
}

export function parentOf(path: string): string {
  const cut = path.replace(/[\\/]+$/, "").replace(/[\\/][^\\/]*$/, "");
  return cut === "" ? "/" : /^[A-Za-z]:$/.test(cut) ? `${cut}\\` : cut;
}

export function formatBytes(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${value.toLocaleString(i18n.locale, { maximumFractionDigits: value < 10 && unit > 0 ? 1 : 0 })} ${units[unit]}`;
}

export function formatStand(time: number): string {
  return new Date(time * 1000).toLocaleString(i18n.locale, { dateStyle: "medium", timeStyle: "short" });
}

// Einstellungen der Oberfläche, die mit umziehen. Zustimmungen gehören bewusst nicht dazu.
const UI_KEYS = [
  LOCALE_KEY,
  THEME_KEY,
  SIMPLE_KEY,
  PARENT_KEY,
  DEFAULT_AGENT_KEY,
  DEFAULT_AUTONOMY_KEY,
  ONBOARDING_KEY,
];

export function collectUi(storage: Pick<Storage, "getItem">): Record<string, string> {
  return Object.fromEntries(
    UI_KEYS.flatMap((key) => {
      const value = storage.getItem(key);
      return value === null ? [] : [[key, value]];
    }),
  );
}

export function applyUi(storage: Pick<Storage, "setItem">, ui: Record<string, string>): void {
  for (const key of UI_KEYS) {
    if (typeof ui[key] === "string") storage.setItem(key, ui[key]);
  }
}

export const backup = {
  overview: () => invoke<BackupOverview>("backup_overview"),
  save: (enabled: boolean, interval: Interval) => invoke("backup_settings_save", { enabled, interval }),
  /** `true`: Der Ordner liegt auf demselben Laufwerk wie die App. */
  setFolder: (path: string | null) => invoke<boolean>("backup_set_folder", { path }),
  offer: () => invoke<boolean>("backup_offer"),
  answerOffer: () => invoke("backup_offer_answer"),
  /** Gibt zurück, was sich nicht verschlüsseln ließ. */
  protect: (password: string) => invoke<string[]>("backup_protect", { password }),
  unprotect: () => invoke("backup_unprotect"),
  changePassword: (password: string) => invoke("backup_password", { password }),
  unlock: (password: string) => invoke("backup_unlock", { password }),
  seal: () => invoke<string[]>("backup_seal"),
  rehearse: (path: string) => invoke("backup_rehearse", { path }),
  exclude: (path: string, excluded: boolean) => invoke("backup_exclude", { path, excluded }),
  run: (path: string | null = null) => invoke("backup_run", { path }),
  restore: (dir: string, time: number, parent: string) =>
    invoke<Pick<ProjectView, "id" | "name" | "path">>("backup_restore", { dir, time, parent }),
  /** Ohne `repo` entsteht ein neues, privates Repository. */
  addMirror: (path: string, accountId: string, repo: string | null) => invoke("mirror_add", { path, accountId, repo }),
  setMirrorEnabled: (path: string, id: string, enabled: boolean) =>
    invoke("mirror_set_enabled", { path, id, enabled }),
  removeMirror: (path: string, id: string) => invoke("mirror_remove", { path, id }),
  runMirror: (path: string, id: string) => invoke("mirror_run", { path, id }),
  exportApp: (file: string, withHistory: boolean, ui: Record<string, string>) =>
    invoke<string[]>("app_data_export", { file, withHistory, ui }),
  importApp: (file: string) => invoke<Record<string, string>>("app_data_import", { file }),
  restart: () => invoke("app_restart"),
  onChanged: (handler: () => void): Promise<UnlistenFn> => listen("backup-changed", handler),
};
