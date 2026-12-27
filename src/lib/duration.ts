import { t } from "#lib/i18n/index.svelte";

/** Arbeitszeit, etwa „1 Std. 20 Min.“. */
export function duration(minutes: number): string {
  if (minutes < 1) return t("effort.short");
  const total = Math.round(minutes);
  const [h, m] = [Math.floor(total / 60), total % 60];
  if (h === 0) return t("effort.minutes", { m });
  return m === 0 ? t("effort.hours", { h }) : t("effort.both", { h, m });
}
