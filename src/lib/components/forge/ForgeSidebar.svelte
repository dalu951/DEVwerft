<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import {
    filterRepos,
    kindName,
    type Account,
    type ForgeRepo,
    type Listing,
    type RepoVisibility,
  } from "#lib/forge";
  import ForgeMore from "#lib/components/forge/ForgeMore.svelte";
  import { emptyListText } from "#lib/components/forge/helpers";

  let {
    accounts,
    activeId,
    repos,
    reposLoaded,
    repoLimit,
    activeRepo,
    busy,
    onSelectAccount,
    onDisconnect,
    onSelectRepo,
    onLoadMoreRepos,
  }: {
    accounts: Account[];
    activeId: string | null;
    repos: Listing<ForgeRepo>;
    reposLoaded: boolean;
    repoLimit: number;
    activeRepo: ForgeRepo | null;
    busy: boolean;
    onSelectAccount: (id: string) => void;
    onDisconnect: (id: string) => void;
    onSelectRepo: (repo: ForgeRepo) => void;
    onLoadMoreRepos: () => void;
  } = $props();

  let repoQuery = $state("");
  let visibility = $state<RepoVisibility>("all");
  const visibleRepos = $derived(filterRepos(repos.items, repoQuery, visibility));
</script>

<section class="card">
  <div class="group-title"><span>{t("forges.accounts")}</span></div>
  <ul class="files">
    {#each accounts as account (account.id)}
      <li class={{ selected: account.id === activeId }}>
        <button class="file-btn" title={account.id} onclick={() => onSelectAccount(account.id)}>
          <span class="name">{account.id}</span>
          <span class="kind">{kindName[account.kind]}</span>
        </button>
        <button class="icon-btn" title={t("forges.disconnect")} onclick={() => onDisconnect(account.id)}>×</button>
      </li>
    {/each}
  </ul>
  <div class="group-title"><span>{t("forges.repos", { n: visibleRepos.length })}</span></div>
  <div class="forge-filters">
    <input type="search" bind:value={repoQuery} placeholder={t("forges.searchRepos")} aria-label={t("forges.searchRepos")} />
    <div class="seg-row">
      <button class={{ active: visibility === "all" }} onclick={() => (visibility = "all")}>{t("forges.visibilityAll")}</button>
      <button class={{ active: visibility === "private" }} onclick={() => (visibility = "private")}>{t("forges.visibilityPrivate")}</button>
      <button class={{ active: visibility === "public" }} onclick={() => (visibility = "public")}>{t("forges.visibilityPublic")}</button>
    </div>
  </div>
  <ul class="files">
    {#each visibleRepos as repo (repo.full_name)}
      <li class={{ selected: repo.full_name === activeRepo?.full_name }}>
        <button class="file-btn" onclick={() => onSelectRepo(repo)}>
          <span class="name">{repo.full_name}</span>
          <span class="kind">{repo.private ? t("forges.private") : t("forges.public")}</span>
        </button>
      </li>
    {:else}
      <li class="muted">{emptyListText(repos, reposLoaded, busy, t("forges.noRepos"))}</li>
    {/each}
  </ul>
  <ForgeMore
    list={repos}
    limit={repoLimit}
    text={t("forges.reposTruncated", { n: repos.items.length })}
    {busy}
    onLoadMore={onLoadMoreRepos}
  />
</section>

<style>
  .forge-filters {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 6px 0;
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
</style>
