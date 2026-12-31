import type { Period } from "#lib/history";

/** Welchen Zeitraum der Verbrauch beim nächsten Öffnen zeigen soll. */
class UsageWish {
  period: Period | null = null;

  take(): Period | null {
    const period = this.period;
    this.period = null;
    return period;
  }
}

export const usageWish = new UsageWish();
