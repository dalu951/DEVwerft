import { t } from "#lib/i18n/index.svelte";
import type { Listing } from "#lib/forge";

/** Text für eine leere Liste. Nach einem Fehler ist sie nicht leer, sondern unbekannt. */
export function emptyListText(list: Listing<unknown>, loaded: boolean, busy: boolean, empty: string): string {
  if (list.items.length) return t("forges.noMatches");
  if (loaded) return empty;
  return busy ? t("common.loading") : t("forges.notLoaded");
}
