import type { CheckOutcome } from "#lib/flow";

/** Eine Prüfung von DEVwerft nach der Arbeit eines Agenten. */
export interface CheckNote {
  name: string;
  outcome: CheckOutcome;
  /** Warum sie nicht lief. */
  why?: string;
}

/** Alle Gründe, jeder einmal: Fehlen Pakete, trifft das meist mehrere Prüfungen. */
export const reasons = (checks: CheckNote[]): string[] => [
  ...new Set(checks.flatMap((check) => (check.outcome === "unavailable" && check.why ? [check.why] : []))),
];
