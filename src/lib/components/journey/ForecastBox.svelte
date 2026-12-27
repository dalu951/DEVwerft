<script lang="ts">
  // Was der Bau voraussichtlich braucht, direkt über „Genau so bauen“.
  import LimitField from "#lib/components/journey/LimitField.svelte";
  import { costSpan, notes, paid, timeSpan, type Forecast, type Limit } from "#lib/effort";
  import type { QuotaWindow } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { quotaText } from "#lib/quota.svelte";

  let {
    forecast,
    quota,
    busy,
    limit = $bindable(),
    adjustable,
  }: {
    forecast: Forecast;
    quota: QuotaWindow[];
    busy: boolean;
    limit?: Limit | null;
    /** Am Handy gibt es keine Grenze, dort ließe sie sich nicht erhöhen. */
    adjustable: boolean;
  } = $props();

  const cost = $derived(paid(forecast) ? costSpan(forecast) : null);
  const left = $derived(forecast.billing === "plan" ? quotaText(quota) : null);
</script>

<h3>{t("effort.title")}</h3>
<div class="box">
  <p class="big">
    <span>{t("effort.time")} <strong>{t("effort.about", { span: timeSpan(forecast) })}</strong></span>
    {#if cost}<span>{t("effort.cost")} <strong>{t("effort.about", { span: cost })}</strong></span>{/if}
  </p>
  <p class="ui-muted">{notes(forecast).join(" ")}</p>
  {#if left}<p class="ui-muted">{left}</p>{/if}
  {#if adjustable}
    {#key forecast.limit.unit}
      <LimitField suggested={forecast.limit} on={forecast.billing === "usage"} {busy} bind:limit />
    {/key}
  {/if}
</div>

<style>
  h3 { font-size: 14px; margin: 24px 0 10px; }
  .box { display: flex; flex-direction: column; gap: 10px; }
  p { margin: 0; font-size: 13px; line-height: 1.5; }
  .big { display: flex; flex-wrap: wrap; gap: 6px 28px; font-size: 15px; }
</style>
