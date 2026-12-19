// Ideen und nächste Schritte (ADR-0031). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/ideas und src-tauri/src/commands/ideas.rs.
import { invoke } from "@tauri-apps/api/core";
import type { HarnessKind } from "$lib/harness";

export type IdeaKind = "next_step" | "improvement" | "quality";
export type Effort = "small" | "medium" | "large";
export type IdeaStatus = "new" | "later" | "adopted" | "dismissed";
export type Trigger = "manual" | "after_step" | "merge" | "interval";

export interface Idea {
  id: string;
  kind: IdeaKind;
  title: string;
  detail: string;
  why: string;
  effort: Effort;
  phase: string | null;
  acceptance: string[];
  status: IdeaStatus;
  trigger: Trigger;
  created: number;
  decided?: number | null;
  task?: string | null;
}

export interface IdeasOut {
  ideas: Idea[];
  last_run: number | null;
  last_trigger: Trigger | null;
  last_error: string | null;
  searching: boolean;
}

export interface IdeaSettings {
  enabled: boolean;
  after_steps: boolean;
  on_merge: boolean;
  interval_hours: number;
  cooldown_minutes: number;
  max_open: number;
  harness: HarnessKind | null;
}

export interface AdoptedOut {
  task: string;
  lines: string[];
  planning: boolean;
}

export const ideasApi = {
  list: (repo: string) => invoke<IdeasOut>("ideas_list", { repo }),
  search: (repo: string) => invoke<boolean>("ideas_search", { repo }),
  setStatus: (repo: string, id: string, status: Exclude<IdeaStatus, "adopted">) =>
    invoke<void>("ideas_set_status", { repo, id, status }),
  adopt: (repo: string, id: string) => invoke<AdoptedOut>("ideas_adopt", { repo, id }),
  settings: () => invoke<IdeaSettings>("ideas_settings"),
  saveSettings: (settings: IdeaSettings) => invoke<void>("ideas_save_settings", { settings }),
};

export const kindLabel: Record<IdeaKind, string> = {
  next_step: "Nächster Schritt",
  improvement: "Verbesserung",
  quality: "Qualität",
};

export const effortLabel: Record<Effort, string> = {
  small: "klein",
  medium: "mittel",
  large: "groß",
};

export const triggerLabel: Record<Trigger, string> = {
  manual: "auf Wunsch",
  after_step: "nach einem Arbeitsschritt",
  merge: "nach neuen Änderungen",
  interval: "beim regelmäßigen Blick",
};

/** Abstände für den regelmäßigen Blick. */
export const INTERVALS: { hours: number; label: string }[] = [
  { hours: 0, label: "nie" },
  { hours: 6, label: "alle 6 Stunden" },
  { hours: 24, label: "täglich" },
  { hours: 168, label: "wöchentlich" },
];

/** Ideen eines Status; offene neueste zuerst, erledigte zuletzt entschiedene zuerst. */
export function byStatus(ideas: Idea[], status: IdeaStatus): Idea[] {
  return ideas
    .filter((i) => i.status === status)
    .sort((a, b) => (b.decided ?? b.created) - (a.decided ?? a.created));
}

/** „vor 5 Min.“, „vor 3 Std.“, „vor 2 Tagen“. `now` in Sekunden. */
export function ago(at: number, now = Date.now() / 1000): string {
  const s = Math.max(0, now - at);
  if (s < 60) return "gerade eben";
  if (s < 3600) return `vor ${Math.floor(s / 60)} Min.`;
  if (s < 86_400) return `vor ${Math.floor(s / 3600)} Std.`;
  const days = Math.floor(s / 86_400);
  return days === 1 ? "gestern" : `vor ${days} Tagen`;
}
