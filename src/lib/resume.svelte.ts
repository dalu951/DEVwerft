import { SvelteDate } from "svelte/reactivity";
import { Channel, invoke } from "#lib/tauri";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { FlowEvent } from "#lib/flow";
import { hooksConsent, type Autonomy, type HarnessKind } from "#lib/harness";
import { i18n, t } from "#lib/i18n/index.svelte";
import type { SessionUpdate } from "#lib/queue.svelte";

// Unterbrochene Arbeit fortsetzen (ADR-0079). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/harness/limit.rs und history/planned.rs.

/** Der Anbieter nimmt gerade nichts an, bis `until` (Unix-Sekunden), falls bekannt. */
export interface Limit {
  until: number | null;
}

export type Work = "session" | "parallel" | "flow";

export interface Planned {
  work: Work;
  id: string;
  workdir: string;
  harness: HarnessKind;
  at: number;
}

/** Womit eine Sitzung weitergeht. */
export interface Setup {
  autonomy: Autonomy;
  ask: boolean;
}

/** Der Anbieter rundet, und Uhren gehen verschieden. */
const MARGIN = 60;
const HOUR = 3600;

const setupArg = (setup: Setup) => ({ ...setup, hooks: hooksConsent() });

export const resumeApi = {
  session: (historyId: string, setup: Setup, onEvent: Channel<SessionUpdate>, overBudget: boolean) =>
    invoke<void>("resume_now", { historyId, setup: setupArg(setup), text: t("resume.text"), onEvent, overBudget }),
  /** ID zum Anhalten. */
  flow: (historyId: string, onEvent: Channel<FlowEvent>, overBudget: boolean) =>
    invoke<number>("resume_flow", { historyId, hooks: hooksConsent(), onEvent, overBudget }),
  /** Arbeit ist gerade von selbst weitergegangen. */
  onResumed: (handler: (what: { work: Work; id: string }) => void): Promise<UnlistenFn> =>
    listen<{ work: Work; id: string }>("work-resumed", (e) => handler(e.payload)),
};

/** Was vorgemerkt ist, über alle Projekte. */
class Plans {
  list = $state<Planned[]>([]);

  of(id: string | null): Planned | undefined {
    return this.list.find((p) => p.id === id);
  }

  async load() {
    this.list = await invoke<Planned[]>("resume_list");
  }

  async set(work: Work, id: string, at: number, setup: Setup) {
    this.list = await invoke<Planned[]>("resume_plan", { work, id, at, setup: setupArg(setup), text: t("resume.text") });
  }

  async cancel(id: string) {
    this.list = await invoke<Planned[]>("resume_cancel", { id });
  }
}

export const plans = new Plans();

export type Outlook = "at" | "now" | "unknown";

/** Ob der Agent schon wieder frei sein müsste. */
export function outlook(limit: Limit, now = Date.now() / 1000): Outlook {
  if (limit.until === null) return "unknown";
  return limit.until <= now ? "now" : "at";
}

/** Wann es von selbst weitergehen kann. */
export function restartAt(limit: Limit, now = Date.now() / 1000): number {
  return limit.until === null ? Math.round(now) + HOUR : limit.until + MARGIN;
}

/** Heute genügt die Uhrzeit, sonst gehört der Tag dazu. */
export function clock(seconds: number, now: Date = new SvelteDate()): { time: string; today: boolean } {
  const date = new SvelteDate(seconds * 1000);
  const today = date.toDateString() === now.toDateString();
  const time = date.toLocaleTimeString(i18n.locale, { hour: "2-digit", minute: "2-digit" });
  if (today) return { time, today };
  return { time: `${date.toLocaleDateString(i18n.locale, { day: "numeric", month: "short" })}, ${time}`, today };
}
