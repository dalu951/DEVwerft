import { invoke } from "@tauri-apps/api/core";
import { t } from "$lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/learn
export interface Insight {
  id: string;
  trigger: string;
  action: string;
  confidence: number;
  domain: string | null;
  scope: "project" | "global";
}

export interface AdoptedRule {
  id: string;
  text: string;
}

export interface LearningOverview {
  enabled: boolean;
  problem: string | null;
  insights: Insight[];
  rules: AdoptedRule[];
}

/** Vorschlag für den Regeltext: „Wann: was“. */
export function ruleText(insight: Insight): string {
  const trigger = insight.trigger.trim();
  if (!trigger) return insight.action;
  return `${trigger.charAt(0).toUpperCase()}${trigger.slice(1)}: ${insight.action}`;
}

/** Sicherheit in Worten. */
export function certainty(confidence: number): { label: string; tone: "ok" | "warn" | "neutral" } {
  if (confidence >= 0.7) return { label: t("learn.sure"), tone: "ok" };
  if (confidence >= 0.5) return { label: t("learn.likely"), tone: "warn" };
  return { label: t("learn.tentative"), tone: "neutral" };
}

export const learning = {
  overview: (project: string) => invoke<LearningOverview>("learning_overview", { project }),
  setEnabled: (enabled: boolean) => invoke<void>("learning_set_enabled", { enabled }),
  adopt: (project: string, id: string | null, text: string) =>
    invoke<AdoptedRule>("learning_adopt", { project, id, text }),
  updateRule: (project: string, id: string, text: string) =>
    invoke<AdoptedRule>("learning_update_rule", { project, id, text }),
  rawFile: (project: string) => invoke<string>("learning_raw_file", { project }),
  removeRule: (project: string, id: string) => invoke<void>("learning_remove_rule", { project, id }),
  dismiss: (project: string, id: string) => invoke<void>("learning_dismiss", { project, id }),
  share: (project: string, id: string) => invoke<void>("learning_share", { project, id }),
};
