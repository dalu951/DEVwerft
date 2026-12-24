<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { applyStyle, designApi, styleAttr, type DesignChoice, type DesignStyle } from "#lib/design";
  import { labels, t } from "#lib/i18n/index.svelte";

  // Fertige Stile zur Auswahl. Auch einzeln nutzbar, z. B. beim Anlegen eines
  // Projekts: `bind:value` liefert die Wahl, `null` heißt noch keine.
  let {
    value = $bindable(null),
    label = t("design.styles"),
  }: { value?: DesignChoice | null; label?: string } = $props();

  interface Card {
    style: DesignStyle;
    css: string;
  }

  let cards = $state<Card[]>([]);
  let error = $state<string | null>(null);
  const names = labels("design.style");

  async function load() {
    try {
      const styles = await designApi.styles();
      cards = await Promise.all(
        styles.map(async (style) => {
          const preview = await designApi.preview(style.choice);
          return { style, css: styleAttr(style.choice.mode === "dark" ? preview.dark : preview.light) };
        }),
      );
      if (!value && styles.length) value = styles[0].choice;
    } catch (err) {
      error = String(err);
    }
  }
  load();
</script>

{#if error}<p class="ui-err note" role="alert"><Pointed text={error} /></p>{/if}
<div class="styles" role="radiogroup" aria-label={label}>
  {#each cards as { style, css } (style.id)}
    <button
      type="button"
      role="radio"
      aria-checked={value?.style === style.id}
      class="style-card"
      class:selected={value?.style === style.id}
      onclick={() => (value = applyStyle(style, value))}
    >
      <span class="mini" style={css} aria-hidden="true">
        <span class="mini-card">
          <span class="mini-title">Aa</span>
          <span class="mini-line"></span>
          <span class="mini-btn"></span>
        </span>
      </span>
      <strong>{names[style.id]}</strong>
      <span class="ui-muted small">{names[`${style.id}Text`]}</span>
    </button>
  {/each}
</div>

<style>
  .styles { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 10px; }
  .style-card {
    all: unset; box-sizing: border-box; display: flex; flex-direction: column; gap: 2px; padding: 8px 8px 10px;
    border: 1px solid var(--border); border-radius: 12px; cursor: pointer; background: var(--surface);
  }
  .style-card:hover { border-color: var(--text-subtle); }
  .style-card.selected { border-color: var(--primary-bg); box-shadow: 0 0 0 1px var(--primary-bg); }
  .style-card:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .style-card strong { font-weight: 600; font-size: 13px; padding: 0 2px; }
  .small { font-size: 12px; line-height: 1.35; padding: 0 2px; }
  .note { padding: 10px 14px; border-radius: 8px; }
  .mini { display: block; padding: 10px 10px 0; margin-bottom: 8px; border-radius: 7px; overflow: hidden; background: var(--color-bg); border: 1px solid var(--color-border); }
  .mini-card {
    display: flex; flex-direction: column; gap: 6px; align-items: flex-start; padding: 8px 10px 12px;
    background: var(--color-surface); border: 1px solid var(--color-border); border-bottom: 0;
    border-radius: min(var(--radius-md), 14px) min(var(--radius-md), 14px) 0 0; box-shadow: var(--shadow-md);
  }
  .mini-title { font-family: var(--font-heading); font-size: 19px; line-height: 1.1; font-weight: 600; color: var(--color-text); }
  .mini-line { width: 80%; height: 4px; border-radius: 2px; background: var(--color-text-muted); opacity: .55; }
  .mini-btn { width: 46px; height: 14px; border-radius: min(var(--radius-md), 7px); background: var(--color-primary); }
</style>
