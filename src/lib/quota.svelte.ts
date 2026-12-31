// Restkontingent beim Anbieter (ADR-0086): zuletzt gemeldeter Stand je Agent.
// Er steht nur im Speicher, denn nach einem Neustart wäre er veraltet.
import { SvelteDate } from "svelte/reactivity";
import { i18n, t } from "#lib/i18n/index.svelte";
import type { HarnessKind, QuotaWindow } from "./harness";
import { clock } from "./resume.svelte";

class Quota {
  private known = $state<Partial<Record<HarnessKind, QuotaWindow[]>>>({});

  set(harness: HarnessKind, windows: QuotaWindow[]) {
    this.known[harness] = windows;
  }

  of(harness: HarnessKind | null): QuotaWindow[] {
    return (harness && this.known[harness]) || [];
  }
}

export const quota = new Quota();

/** Etwa „Restkontingent: 62 % bis 14:20 · 80 % bis 29. Dez., 09:00“, sonst null. */
export function quotaText(windows: QuotaWindow[], now: Date = new SvelteDate()): string | null {
  const percent = new Intl.NumberFormat(i18n.locale, { style: "percent" });
  const parts = windows
    // Danach zählt der Anbieter neu, der alte Stand stimmt nicht mehr.
    .filter((w) => w.until === null || w.until * 1000 > now.getTime())
    .map((w) => {
      const left = percent.format(w.left / 100);
      return w.until === null ? left : t("quota.until", { left, time: clock(w.until, now).time });
    });
  return parts.length > 0 ? t("quota.left", { parts: parts.join(" · ") }) : null;
}
