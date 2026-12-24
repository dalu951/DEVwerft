<script lang="ts">
  // Tests, die fehlen oder nicht mehr laufen. Ein Hinweis, keine Sperre (ADR-0083).
  import { t } from "#lib/i18n/index.svelte";
  import { alarmText, type Alarm } from "#lib/proof.svelte";

  let { items }: { items: Alarm[] } = $props();
</script>

{#if items.length}
  <section class="alarms" role="status">
    <strong>{t("proof.alarmTitle", { count: items.length })}</strong>
    <ul>
      {#each items as item, i (i)}
        <li>{alarmText(item)}{#if item.name}<span class="path">{item.path}</span>{/if}</li>
      {/each}
    </ul>
    <p>{t("proof.alarmHint")}</p>
  </section>
{/if}

<style>
  .alarms { background: var(--warn-bg); color: var(--warn-fg); border-radius: 10px; padding: 10px 14px; margin: 8px 0; font-size: 13px; }
  ul { margin: 6px 0; padding-left: 18px; max-height: 220px; overflow: auto; }
  li { overflow-wrap: anywhere; }
  p { margin: 0; }
  .path { margin-left: 8px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; }
</style>
