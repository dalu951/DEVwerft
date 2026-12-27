<script lang="ts">
  // Wo der Bau anhält und fragt. `limit` ist `null` ohne Grenze und `undefined`,
  // solange keine brauchbare Zahl dasteht.
  import { readLimit, shownLimit, type Limit } from "#lib/effort";
  import { t } from "#lib/i18n/index.svelte";

  let {
    suggested,
    on,
    busy,
    limit = $bindable(),
  }: {
    suggested: Limit;
    /** Anfangs angehakt? */
    on: boolean;
    busy: boolean;
    limit?: Limit | null;
  } = $props();

  // Nur der Anfangswert zählt, danach entscheidet der Mensch.
  // svelte-ignore state_referenced_locally
  let asks = $state(on);
  let typed = $state<string | number | null>(null);
  const uid = $props.id();
  const value = $derived(typed ?? shownLimit(suggested));

  $effect(() => {
    limit = asks ? (readLimit(suggested.unit, value) ?? undefined) : null;
  });
</script>

<div class="limit">
  <label><input type="checkbox" bind:checked={asks} disabled={busy} /> <span id="{uid}-ask">{t("effort.ask")}</span></label>
  <input
    class="ui-input"
    type="number"
    min="0"
    step="any"
    {value}
    oninput={(e) => (typed = e.currentTarget.value)}
    disabled={busy || !asks}
    aria-labelledby="{uid}-ask {uid}-unit"
    aria-invalid={asks && limit === undefined}
    aria-describedby={asks && limit === undefined ? `${uid}-bad` : undefined}
  />
  <span id="{uid}-unit">{t(suggested.unit === "cents" ? "effort.usd" : "effort.hoursUnit")}</span>
</div>
{#if asks && limit === undefined}<p class="bad" id="{uid}-bad" role="alert">{t("effort.limitBad")}</p>{/if}

<style>
  .limit { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  label { display: flex; align-items: center; gap: 8px; }
  .ui-input { width: 90px; }
  .bad { margin: 6px 0 0; color: var(--err-fg); }
</style>
