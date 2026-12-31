<script lang="ts">
  import { dayName } from "#lib/automations";
  import { t } from "#lib/i18n/index.svelte";

  // Wochentage an- und abwählen, 0 = Montag. Der Name enthält auch das Kürzel, damit
  // Sprachsteuerung findet, was zu sehen ist.
  let { days = $bindable() }: { days: number[] } = $props();

  function toggle(day: number) {
    days = days.includes(day) ? days.filter((d) => d !== day) : [...days, day];
  }
</script>

<div class="days" role="group" aria-label={t("automations.days")}>
  {#each { length: 7 } as _, day (day)}
    <button type="button" class:chosen={days.includes(day)} aria-pressed={days.includes(day)} aria-label={`${dayName(day)}, ${dayName(day, "long")}`} onclick={() => toggle(day)}>
      {dayName(day)}
    </button>
  {/each}
</div>

<style>
  .days { display: flex; flex-wrap: wrap; gap: 4px; }
  button { font: inherit; min-width: 40px; padding: 6px 8px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: var(--text-muted); cursor: pointer; }
  button.chosen { background: var(--primary-bg); border-color: var(--primary-bg); color: var(--primary-fg); }
</style>
