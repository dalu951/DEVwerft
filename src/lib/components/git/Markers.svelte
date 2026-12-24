<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import type { Leftover } from "#lib/git";

  // Konfliktzeichen, die beim Lösen stehen blieben. Ob das ein Rest oder Absicht
  // ist, etwa in Testdaten, entscheidet der Mensch (ADR-0102).
  let {
    found,
    busy,
    onAccept,
    onAskAgent,
  }: {
    found: Leftover[];
    busy: boolean;
    onAccept: () => void;
    onAskAgent?: () => void;
  } = $props();

  const SHOWN = 8;
</script>

<div class="markers" role="alert">
  <strong>{t("markers.title")}</strong>
  <span>{t("markers.text")}</span>
  <ul>
    {#each found.slice(0, SHOWN) as left (`${left.path}:${left.line}`)}
      <li>{t("markers.place", { path: left.path, line: left.line })} <code>{left.text}</code></li>
    {/each}
    {#if found.length > SHOWN}<li>{t("markers.more", { count: found.length - SHOWN })}</li>{/if}
  </ul>
  <div class="row">
    {#if onAskAgent}<button class="ui-btn" disabled={busy} onclick={onAskAgent}>{t("markers.agent")}</button>{/if}
    <button class="ui-btn" disabled={busy} onclick={onAccept}>{t("markers.accept")}</button>
  </div>
</div>

<style>
  .markers { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; font-size: 13px; line-height: 1.5; background: var(--warn-bg); color: var(--warn-fg); border-radius: 8px; padding: 10px 12px; margin: 10px 0 0; }
  ul { margin: 0; padding-left: 18px; }
  li { overflow-wrap: anywhere; }
  .row { display: flex; flex-wrap: wrap; gap: 8px; }
</style>
