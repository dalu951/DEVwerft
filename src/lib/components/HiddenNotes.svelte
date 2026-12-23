<script lang="ts">
  // Zeigt, was aus fremden Texten entfernt wurde (ADR-0045). Der Inhalt
  // erscheint nur als Text, nie als HTML.
  import type { Hidden } from "#lib/foreign";
  import { t } from "#lib/i18n/index.svelte";

  let { items }: { items: Hidden[] } = $props();
</script>

{#if items.length}
  <details class="hidden-notes">
    <summary>{t("foreign.title", { count: items.length })}</summary>
    <p>{t("foreign.hint")}</p>
    <ul>
      {#each items as item, i (i)}
        <li>
          <span>{t(`foreign.source.${item.source}`)} · {t(`foreign.kind.${item.kind}`)}</span>
          <pre>{item.text}</pre>
        </li>
      {/each}
    </ul>
  </details>
{/if}

<style>
  .hidden-notes { background: var(--warn-bg); color: var(--warn-fg); border-radius: 10px; padding: 8px 12px; margin: 8px 0; font-size: 13px; }
  summary { cursor: pointer; font-weight: 500; }
  p { margin: 6px 0; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
  li span { font-size: 12px; }
  pre { margin: 2px 0 0; padding: 6px 8px; border-radius: 6px; background: var(--surface); color: var(--text); font-size: 12px; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 160px; overflow: auto; }
</style>
