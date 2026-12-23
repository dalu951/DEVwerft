<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import type { Queued } from "#lib/queue.svelte";

  // Nachrichten, die auf den Agenten warten (ADR-0070).
  let {
    items,
    running,
    steerable,
    disabled = false,
    onmove,
    onsay,
    onedit,
    onremove,
    onsend,
  }: {
    items: Queued[];
    /** Sonst geht es erst mit „Jetzt senden“ weiter. */
    running: boolean;
    /** Der Agent kann mitten in der Arbeit zuhören. */
    steerable: boolean;
    disabled?: boolean;
    onmove: (item: Queued, to: number) => void;
    onsay: (item: Queued) => void;
    onedit: (item: Queued) => void;
    onremove: (item: Queued) => void;
    onsend: () => void;
  } = $props();

  const short = (item: Queued) => (item.text.length > 60 ? `${item.text.slice(0, 60)}…` : item.text);
</script>

<section class="queue" aria-labelledby="h-queue">
  <div class="head">
    <h2 id="h-queue">{running ? t("queue.next") : t("queue.paused")}</h2>
    {#if !running}
      <span class="ui-muted">{t("queue.pausedHint")}</span>
      <button class="ui-btn primary" {disabled} onclick={onsend}>{t("queue.send")}</button>
    {/if}
  </div>
  <ol>
    {#each items as item, at (item.id)}
      <li>
        <div class="text">
          {item.text}
          {#if item.files?.length}<small class="ui-muted">{t("attach.entry", { names: item.files.join(", ") })}</small>{/if}
        </div>
        {#if item.said}
          <span class="ui-muted small" role="status">{t("queue.said")}</span>
        {:else}
          <div class="tools">
            {#if steerable && !item.files?.length}
              <button class="ui-btn" {disabled} onclick={() => onsay(item)}>{t("queue.say")}</button>
            {/if}
            <button class="ui-btn" {disabled} onclick={() => onedit(item)}>{t("queue.edit")}</button>
            {#if items.length > 1}
              <button class="ui-btn icon" disabled={disabled || at === 0} onclick={() => onmove(item, at - 1)} aria-label={t("queue.up", { text: short(item) })}>↑</button>
              <button class="ui-btn icon" disabled={disabled || at === items.length - 1} onclick={() => onmove(item, at + 1)} aria-label={t("queue.down", { text: short(item) })}>↓</button>
            {/if}
            <button class="ui-btn icon" {disabled} onclick={() => onremove(item)} aria-label={t("queue.remove", { text: short(item) })}>✕</button>
          </div>
        {/if}
      </li>
    {/each}
  </ol>
</section>

<style>
  .queue { margin-top: 16px; border: 1px solid var(--border); border-radius: 12px; background: var(--surface); }
  .head { display: flex; align-items: center; gap: 12px; padding: 10px 14px; font-size: 12px; }
  .head .ui-btn { margin-left: auto; font-size: 13px; }
  h2 { font-size: 13px; margin: 0; color: var(--text); }
  ol { list-style: none; margin: 0; padding: 0; max-height: 30vh; overflow-y: auto; }
  li { display: flex; align-items: center; gap: 12px; padding: 8px 14px; border-top: 1px solid var(--border-subtle); }
  .text { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 4.5em; overflow-y: auto; line-height: 1.5; color: var(--text); }
  .text small { display: block; font-size: 12px; }
  .small { font-size: 12px; white-space: nowrap; }
  .tools { display: flex; gap: 6px; flex: none; }
  .tools .ui-btn { font-size: 12px; padding: 4px 10px; }
  .tools .icon { padding: 4px 8px; }
</style>
