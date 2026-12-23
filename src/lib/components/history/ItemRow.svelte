<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ArchiveItem } from "#lib/archive";
  import type { HarnessKind } from "#lib/harness";
  import { spentLine, statusClass, statusLabel, when } from "#lib/history";
  import { t } from "#lib/i18n/index.svelte";

  // Ein Eintrag des Verlaufs, in der Liste und im Papierkorb.
  let {
    item,
    agent,
    project = null,
    onopen,
    actions,
  }: {
    item: ArchiveItem;
    agent: (kind: HarnessKind) => string;
    /** Name des Projekts, wenn die Liste mehrere zeigt. */
    project?: string | null;
    onopen?: () => void;
    actions?: Snippet;
  } = $props();

  const s = $derived(item.summary);
</script>

{#snippet content()}
  <span class="head">
    {#if item.kind === "flow"}<span class="ui-badge ui-neutral">{t("archive.flow")}</span>{/if}
    <span class="title">{s.title || t("history.untitled")}</span>
    {#if s.status !== "done"}<span class="ui-badge {statusClass[s.status]}">{statusLabel[s.status]}</span>{/if}
  </span>
  {#if item.snippet.length}
    <span class="snippet">{#each item.snippet as part, i (i)}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span>
  {/if}
  <span class="ui-muted meta">{[when(s.updated_at), project, agent(s.harness), s.model, spentLine(s.cost_usd, s.tokens)].filter(Boolean).join(" · ")}</span>
{/snippet}

<li>
  {#if onopen}
    <button class="open" onclick={onopen}>{@render content()}</button>
  {:else}
    <div class="open">{@render content()}</div>
  {/if}
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
</li>

<style>
  li { display: flex; align-items: center; gap: 10px; border-top: 1px solid var(--border-subtle); }
  li:first-child { border-top: 0; }
  .open { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; padding: 11px 16px; box-sizing: border-box; }
  button.open { font: inherit; color: inherit; background: none; border: 0; text-align: left; cursor: pointer; }
  button.open:hover .title { text-decoration: underline; }
  button.open:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .head { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .title { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .snippet { font-size: 13px; line-height: 1.5; color: var(--text-soft); overflow-wrap: anywhere; }
  .meta { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  mark { background: var(--warn-bg); color: var(--warn-fg); border-radius: 3px; padding: 0 1px; }
  .actions { display: flex; gap: 8px; padding-right: 12px; }
</style>
