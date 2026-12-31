<script lang="ts">
  // Den Bau für eine Uhrzeit vormerken (ADR-0149).
  import { nextTime, nightTime, readTime, shownTime, type TimeOfDay } from "#lib/journeyHours";
  import { t } from "#lib/i18n/index.svelte";
  import { clock } from "#lib/resume.svelte";

  let {
    busy,
    onPlan,
    onCancel,
  }: {
    busy: boolean;
    onPlan: (at: TimeOfDay) => void;
    onCancel?: () => void;
  } = $props();

  const uid = $props.id();
  let typed = $state(shownTime(nightTime()));
  const time = $derived(readTime(typed));
  const begins = $derived(time && clock(nextTime(time)));

  function plan(event: SubmitEvent) {
    event.preventDefault();
    if (time) onPlan(time);
  }
</script>

<form onsubmit={plan}>
  <div class="row">
    <label for="{uid}-time">{t("journey.tonight.time")}</label>
    <input id="{uid}-time" class="ui-input" type="time" bind:value={typed} required disabled={busy} aria-describedby="{uid}-when {uid}-hint" />
    <span id="{uid}-when" role="status">{#if begins}{t(begins.today ? "journey.tonight.today" : "journey.tonight.day", { time: begins.time })}{/if}</span>
  </div>
  <p id="{uid}-hint" class="ui-muted">{t("journey.tonight.hint")}</p>
  <div class="row">
    <button class="ui-btn primary" disabled={busy || !time}>{t("journey.tonight.plan")}</button>
    {#if onCancel}<button type="button" class="ui-btn" onclick={onCancel} disabled={busy}>{t("journey.cancel")}</button>{/if}
  </div>
</form>

<style>
  form { display: flex; flex-direction: column; gap: 12px; }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  label { font-weight: 500; }
  .ui-input { width: auto; }
  p { margin: 0; font-size: 13px; line-height: 1.5; }
</style>
