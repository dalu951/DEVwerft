<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { filterIssues, type Issue, type Listing } from "#lib/forge";
  import ForgeMore from "#lib/components/forge/ForgeMore.svelte";
  import { emptyListText } from "#lib/components/forge/helpers";

  let {
    repoName,
    issuesUnsupported,
    issues,
    entriesLoaded,
    entryLimit,
    busy,
    entryQuery = $bindable(""),
    showNewIssue = $bindable(false),
    onCreateIssue,
    onLoadMore,
  }: {
    repoName: string;
    issuesUnsupported: boolean;
    issues: Listing<Issue>;
    entriesLoaded: boolean;
    entryLimit: number;
    busy: boolean;
    entryQuery: string;
    showNewIssue: boolean;
    onCreateIssue: (data: { title: string; body: string; labels: string[] }) => Promise<boolean>;
    onLoadMore: () => void;
  } = $props();

  let issueTitle = $state("");
  let issueBody = $state("");
  let issueLabels = $state("");

  const visibleIssues = $derived(filterIssues(issues.items, entryQuery));

  async function submitIssue() {
    if (!issueTitle.trim()) return;
    const labels = issueLabels
      .split(",")
      .map((l) => l.trim())
      .filter(Boolean);
    const ok = await onCreateIssue({
      title: issueTitle.trim(),
      body: issueBody.trim(),
      labels,
    });
    if (ok) {
      issueTitle = issueBody = issueLabels = "";
      showNewIssue = false;
    }
  }
</script>

<div class="row" style="justify-content: space-between; margin-top: 12px">
  <h3 style="margin: 0">{t("forges.openIssues", { repo: repoName })}</h3>
  {#if !issuesUnsupported}
    <button class="secondary" onclick={() => (showNewIssue = !showNewIssue)} disabled={busy}>{t("forges.newIssue")}</button>
  {/if}
</div>
{#if issuesUnsupported}
  <p class="muted" style="margin-top: 12px">{t("forges.issuesUnsupported")}</p>
{:else}
  {#if showNewIssue}
    <div class="form" style="margin-top: 12px">
      <input type="text" placeholder={t("forges.issueTitlePlaceholder")} bind:value={issueTitle} aria-label={t("forges.prTitle")} />
      <input type="text" placeholder={t("forges.issueLabelsPlaceholder")} bind:value={issueLabels} aria-label={t("forges.issueLabelsPlaceholder")} />
      <textarea placeholder={t("forges.description")} bind:value={issueBody} aria-label={t("forges.description")}></textarea>
      <p style="margin: 0">
        <button class="primary" onclick={submitIssue} disabled={busy || !issueTitle.trim()}>{t("forges.createIssue")}</button>
      </p>
    </div>
  {/if}
  <input class="entry-search" type="search" bind:value={entryQuery} placeholder={t("forges.searchIssues")} aria-label={t("forges.searchIssues")} />
  <ul class="log" style="margin-top: 12px">
    {#each visibleIssues as issue (issue.number)}
      <li>
        <span class="sha">#{issue.number}</span>
        <span class="summary">{issue.title}</span>
        <span class="meta">{issue.author}{issue.labels.length ? ` · ${issue.labels.join(", ")}` : ""}</span>
      </li>
    {:else}
      <li class="muted">{emptyListText(issues, entriesLoaded, busy, t("forges.noIssues"))}</li>
    {/each}
  </ul>
  <ForgeMore
    list={issues}
    limit={entryLimit}
    text={t("forges.entriesTruncated", { n: issues.items.length })}
    {busy}
    {onLoadMore}
  />
{/if}

<style>
  .entry-search {
    width: 100%;
    margin-top: 12px;
  }
</style>
