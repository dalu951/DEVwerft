<script lang="ts">
  import AreaBadge, { type Badge } from "#lib/components/AreaBadge.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { sectionLabel, type Area, type Entry } from "#lib/sections";

  // Die Bereiche eines Eintrags der Seitenleiste (ADR-0115). Es sind Orte wie die Einträge
  // selbst, deshalb eine Navigation und keine `tablist`.
  let {
    entry,
    active,
    reaches,
    badge,
    onPick,
  }: { entry: Entry; active: Area; reaches: (area: Area) => boolean; badge: (area: Area) => Badge | null; onPick: (area: Area) => void } = $props();
</script>

<div class="area-tabs" role="navigation" aria-label={t(entry.label)}>
  {#each entry.areas as area (area)}
    {@const mark = badge(area)}
    <button class:active={area === active} aria-current={area === active ? "page" : undefined} disabled={!reaches(area)} onclick={() => onPick(area)}>
      {t(sectionLabel[area])}
      {#if mark}<AreaBadge {...mark} />{/if}
    </button>
  {/each}
</div>

<style>
  .area-tabs { display: flex; flex-wrap: wrap; gap: 4px; flex: none; padding: 10px 40px 0; border-bottom: 1px solid var(--border); background: var(--bg); }
  button { all: unset; display: flex; align-items: center; gap: 6px; padding: 8px 12px 10px; margin-bottom: -1px; border-bottom: 2px solid transparent; border-radius: 6px 6px 0 0; color: var(--text-muted); cursor: pointer; }
  button:hover { color: var(--text); }
  button.active { color: var(--text); font-weight: 500; border-bottom-color: var(--accent); }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  button:disabled { opacity: 0.45; cursor: default; }
  button:first-child { margin-left: -12px; }
  @media (max-width: 820px) {
    .area-tabs { padding: 6px 16px 0; }
  }
</style>
