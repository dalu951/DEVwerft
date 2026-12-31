<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import {
    filterPulls,
    type KindForm,
    type Listing,
    type NewPullRequest,
    type PrState,
    type PullRequest,
  } from "#lib/forge";
  import ForgeMore from "#lib/components/forge/ForgeMore.svelte";
  import { emptyListText } from "#lib/components/forge/helpers";

  let {
    prs,
    prState,
    pulls,
    entriesLoaded,
    entryLimit,
    defaultBranch,
    busy,
    entryQuery = $bindable(""),
    showNewPr = $bindable(false),
    onSwitchState,
    onOpenDetail,
    onCreatePr,
    onLoadMore,
  }: {
    prs: KindForm;
    prState: PrState;
    pulls: Listing<PullRequest>;
    entriesLoaded: boolean;
    entryLimit: number;
    defaultBranch: string;
    busy: boolean;
    entryQuery: string;
    showNewPr: boolean;
    onSwitchState: (state: PrState) => void;
    onOpenDetail: (pr: PullRequest) => void;
    onCreatePr: (pr: NewPullRequest) => Promise<boolean>;
    onLoadMore: () => void;
  } = $props();

  let prTitle = $state("");
  let prHead = $state("");
  let prBase = $state("");
  let prBody = $state("");

  const visiblePulls = $derived(filterPulls(pulls.items, entryQuery));

  function openNewPr() {
    showNewPr = true;
    prBase = defaultBranch || "main";
  }

  async function submitPr() {
    const ok = await onCreatePr({
      title: prTitle,
      head: prHead,
      base: prBase,
      body: prBody,
    });
    if (ok) {
      prTitle = prHead = prBody = "";
      showNewPr = false;
    }
  }
</script>

<div class="row" style="justify-content: space-between; margin-top: 12px; flex-wrap: wrap; gap: 8px">
  <div class="seg-row">
    <button class={{ active: prState === "open" }} onclick={() => onSwitchState("open")}>{t("forges.stateOpen")}</button>
    <button class={{ active: prState === "closed" }} onclick={() => onSwitchState("closed")}>{t("forges.stateClosed")}</button>
    <button class={{ active: prState === "all" }} onclick={() => onSwitchState("all")}>{t("forges.stateAll")}</button>
  </div>
  <button class="secondary" onclick={openNewPr} disabled={busy}>{t("forges.newPr", { pr: prs.prShort })}</button>
</div>
{#if showNewPr}
  <div class="form" style="margin-top: 12px">
    <input type="text" placeholder={t("forges.prTitlePlaceholder")} bind:value={prTitle} aria-label={t("forges.prTitle")} />
    <div class="row">
      <input type="text" placeholder={t("forges.fromBranch")} bind:value={prHead} aria-label={t("forges.sourceBranch")} />
      <span class="muted">→</span>
      <input type="text" placeholder={t("forges.toBranch")} bind:value={prBase} aria-label={t("forges.targetBranch")} />
    </div>
    <textarea placeholder={t("forges.description")} bind:value={prBody} aria-label={t("forges.description")}></textarea>
    <p style="margin: 0">
      <button class="primary" onclick={submitPr} disabled={busy || !prTitle.trim() || !prHead.trim() || !prBase.trim()}>
        {t("forges.createPr", { pr: prs.prShort })}
      </button>
    </p>
  </div>
{/if}
<input class="entry-search" type="search" bind:value={entryQuery} placeholder={t("forges.searchPrs", { pr: prs.prName })} aria-label={t("forges.searchPrs", { pr: prs.prName })} />
<ul class="log" style="margin-top: 12px">
  {#each visiblePulls as pr (pr.number)}
    <li>
      <button class="pr-row" onclick={() => onOpenDetail(pr)}>
        <span class="sha">#{pr.number}</span>
        <span class="summary">{pr.title}{pr.draft ? t("forges.draftSuffix") : ""}</span>
        <span class="meta">{pr.head} → {pr.base} · {pr.author}</span>
      </button>
    </li>
  {:else}
    <li class="muted">{emptyListText(pulls, entriesLoaded, busy, t(prState === "open" ? "forges.noPrs" : "forges.noPrsAny", { pr: prs.prName }))}</li>
  {/each}
</ul>
<ForgeMore
  list={pulls}
  limit={entryLimit}
  text={t("forges.entriesTruncated", { n: pulls.items.length })}
  {busy}
  {onLoadMore}
/>

<style>
  .entry-search {
    width: 100%;
    margin-top: 12px;
  }
  .seg-row {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  .seg-row button {
    padding: 4px 8px;
    font-size: 0.85em;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--text);
    border-radius: 6px;
    cursor: pointer;
  }
  .seg-row button.active {
    background: var(--accent);
    color: var(--primary-fg);
    border-color: var(--accent);
  }
  .pr-row {
    display: flex;
    gap: 8px;
    align-items: baseline;
    width: 100%;
    text-align: left;
    background: none;
    border: none;
    color: inherit;
    padding: 2px 0;
    cursor: pointer;
  }
</style>
