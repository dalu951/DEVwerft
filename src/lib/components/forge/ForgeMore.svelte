<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { MAX_LIST_LIMIT, type Listing } from "#lib/forge";

  let {
    list,
    limit,
    text,
    busy,
    onLoadMore,
  }: {
    list: Listing<unknown>;
    limit: number;
    text: string;
    busy: boolean;
    onLoadMore: () => void;
  } = $props();
</script>

{#if list.truncated}
  <div class="more" role="note">
    <span class="muted">{text}</span>
    {#if limit < MAX_LIST_LIMIT}
      <button class="secondary" onclick={onLoadMore} disabled={busy}>{t("forges.loadMore")}</button>
    {/if}
  </div>
{/if}

<style>
  .more {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
    font-size: 0.85em;
  }
</style>
