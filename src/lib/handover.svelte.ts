import type { HarnessKind } from "#lib/harness";
import type { SessionSummary } from "#lib/history";

/** Was „Sitzungen“ als Nächstes öffnen soll (ADR-0066). */
export type Handover =
  | { kind: "open"; summary: SessionSummary }
  /** Kurzfassung für einen anderen Agenten. Sie startet erst nach dem Prüfen. */
  | { kind: "brief"; brief: string; from: HarnessKind };

class HandoverStore {
  current = $state<{ repo: string; what: Handover } | null>(null);

  set(repo: string, what: Handover) {
    this.current = { repo, what };
  }

  take(repo: string): Handover | null {
    if (this.current?.repo !== repo) return null;
    const { what } = this.current;
    this.current = null;
    return what;
  }
}

export const handover = new HandoverStore();
