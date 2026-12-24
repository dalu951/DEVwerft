// Geführte Fehlersuche. Spiegel der Rust-Typen aus crates/devwerft-core/src/hunt
// und src-tauri/src/commands/hunt.rs (ADR-0080)
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { CommitInfo } from "#lib/git";
import { i18n, t, type MessageKey } from "#lib/i18n/index.svelte";
import type { Level } from "#lib/sandbox";
import { ensureTrusted } from "#lib/trust.svelte";

export interface HuntRequest {
  /** Befehl, der gelingt, wenn der Fehler nicht da ist. */
  check: string;
  setup: string;
  carry: string[];
  good: string | null;
  message: string | null;
  description: string;
}

export type Verdict = "good" | "bad" | "unclear";
export type Reason = "checkout" | "setup" | "missing" | "other-message" | "timed-out";
export type Activity = "laying-out" | "setting-up" | "checking";

export interface Step {
  commit: CommitInfo;
  verdict: Verdict;
  reason: Reason | null;
  output: string;
}

export type Outcome =
  | { outcome: "found"; commit: CommitInfo; steady: boolean }
  | { outcome: "suspects"; commits: CommitInfo[]; total: number }
  | { outcome: "not-shown" }
  | { outcome: "always"; oldest: CommitInfo }
  | { outcome: "unusable"; step: Step }
  | { outcome: "stopped" };

export interface HuntState {
  activity: Activity | null;
  current: CommitInfo | null;
  left: number | null;
  steps: Step[];
  outcome: Outcome | null;
}

export interface HuntView {
  request: HuntRequest;
  state: HuntState;
  running: boolean;
  error: string | null;
}

export interface HuntOptions {
  checks: string[];
  changed: string[];
  tags: string[];
  setup: string;
  carry: string[];
  level: Level;
}

const activities: Record<Activity, MessageKey> = {
  "laying-out": "hunt.layingOut",
  "setting-up": "hunt.settingUp",
  checking: "hunt.checking",
};

const reasons: Record<Reason, MessageKey> = {
  checkout: "hunt.reasonCheckout",
  setup: "hunt.reasonSetup",
  missing: "hunt.reasonMissing",
  "other-message": "hunt.reasonOther",
  "timed-out": "hunt.reasonTimedOut",
};

const verdicts: Record<Verdict, MessageKey> = {
  good: "hunt.good",
  bad: "hunt.bad",
  unclear: "hunt.unclear",
};

export const activityText = (activity: Activity): string => t(activities[activity]);

/** Ergebnis eines Standes, bei unklaren mit dem Grund. */
export function verdictText(step: Pick<Step, "verdict" | "reason">): string {
  return step.verdict === "unclear" && step.reason ? t(reasons[step.reason]) : t(verdicts[step.verdict]);
}

/** Überschrift und Erklärung zum Ergebnis. */
export function outcomeText(outcome: Outcome): { title: string; text: string; tone: "ok" | "warn" } {
  switch (outcome.outcome) {
    case "found":
      return outcome.steady
        ? { title: t("hunt.found"), text: t("hunt.foundText"), tone: "ok" }
        : { title: t("hunt.found"), text: t("hunt.foundShaky"), tone: "warn" };
    case "suspects":
      return { title: t("hunt.suspects", { count: outcome.total }), text: t("hunt.suspectsText"), tone: "warn" };
    case "not-shown":
      return { title: t("hunt.notShown"), text: t("hunt.notShownText"), tone: "warn" };
    case "always":
      return { title: t("hunt.always"), text: t("hunt.alwaysText"), tone: "warn" };
    case "unusable":
      return { title: t("hunt.unusable"), text: verdictText(outcome.step), tone: "warn" };
    case "stopped":
      return { title: t("hunt.stopped"), text: t("hunt.stoppedText"), tone: "warn" };
  }
}

/** Commits, die sich ansehen und erklären lassen. */
export function culprits(outcome: Outcome | null): CommitInfo[] {
  if (outcome?.outcome === "found") return [outcome.commit];
  return outcome?.outcome === "suspects" ? outcome.commits : [];
}

export const huntApi = {
  options: (project: string) => invoke<HuntOptions>("hunt_options", { project }),
  view: (project: string) => invoke<HuntView | null>("hunt_view", { project }),
  /** Startet erst, wenn der Mensch dem Projekt vertraut: Es läuft Code daraus. */
  async start(project: string, request: HuntRequest): Promise<void> {
    await ensureTrusted(project);
    await invoke<void>("hunt_start", { project, request });
  },
  stop: (project: string) => invoke<void>("hunt_stop", { project }),
  clear: (project: string) => invoke<void>("hunt_clear", { project }),
  brief: (project: string) => invoke<string | null>("hunt_brief", { project, answer: i18n.locale }),
  /** Ruft `handler`, sobald sich an der Suche in `project` etwas ändert. */
  onChanged: (project: string, handler: () => void) =>
    listen<string>("hunt-changed", (event) => {
      if (event.payload === project) handler();
    }),
};
