<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { t } from "#lib/i18n/index.svelte";
  import {
    filterIssues,
    filterPulls,
    filterRepos,
    forge,
    kindForm,
    kindName,
    LIST_STEP,
    MAX_LIST_LIMIT,
    repoDirName,
    type Account,
    type ForgeKind,
    type ForgeRepo,
    type Issue,
    type Listing,
    type MergeMethod,
    type PrState,
    type PullRequest,
    type PullRequestDetail,
    type RepoVisibility,
  } from "#lib/forge";
  import { workspace } from "#lib/projects.svelte";
  import Dialog from "#lib/components/Dialog.svelte";

  let accounts = $state<Account[]>([]);
  let activeId = $state<string | null>(null);
  const none = { items: [], truncated: false };
  let repos = $state<Listing<ForgeRepo>>(none);
  let reposLoaded = $state(false);
  let repoLimit = $state(LIST_STEP);
  let repoQuery = $state("");
  let visibility = $state<RepoVisibility>("all");
  let activeRepo = $state<ForgeRepo | null>(null);
  let repoTab = $state<"prs" | "issues">("prs");
  let prState = $state<PrState>("open");
  let pulls = $state<Listing<PullRequest>>(none);
  let entriesLoaded = $state(false);
  let entryLimit = $state(LIST_STEP);
  let entryQuery = $state("");
  let activePr = $state<PullRequestDetail | null>(null);
  let issues = $state<Listing<Issue>>(none);
  let issuesUnsupported = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);

  let showConnect = $state(false);
  let kind = $state<ForgeKind>("git-hub");
  let baseUrl = $state("");
  let email = $state("");
  let token = $state("");
  const form = $derived(kindForm[kind]);
  const activeKind = $derived(accounts.find((a) => a.id === activeId)?.kind ?? "git-hub");
  const prs = $derived(kindForm[activeKind]);
  const visibleRepos = $derived(filterRepos(repos.items, repoQuery, visibility));
  const visiblePulls = $derived(filterPulls(pulls.items, entryQuery));
  const visibleIssues = $derived(filterIssues(issues.items, entryQuery));
  const supportsIssues = $derived(activeKind !== "bitbucket" && activeKind !== "bitbucket-server");
  const canConnect = $derived(
    !!token.trim() && (!form.addressRequired || !!baseUrl.trim()) && (!(form.needsEmail || form.needsUsername) || !!email.trim()),
  );

  let showNewPr = $state(false);
  let prTitle = $state("");
  let prHead = $state("");
  let prBase = $state("");
  let prBody = $state("");
  let commentBody = $state("");
  let mergeMethod = $state<MergeMethod>("merge");

  let showNewIssue = $state(false);
  let issueTitle = $state("");
  let issueBody = $state("");
  let issueLabels = $state("");
  let cloneRegister = $state(true);

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    notice = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function loadAccounts() {
    accounts = await forge.accounts();
    if (!activeId && accounts.length) await selectAccount(accounts[0].id);
  }

  async function selectAccount(id: string) {
    activeId = id;
    activeRepo = null;
    activePr = null;
    pulls = none;
    issues = none;
    repos = none;
    reposLoaded = false;
    repoLimit = LIST_STEP;
    await loadRepos(id);
  }

  async function loadRepos(id: string) {
    const list = await forge.repos(id, repoLimit);
    // Lange Listen dauern. Inzwischen kann ein anderes Konto gewählt sein.
    if (id !== activeId) return;
    repos = list;
    reposLoaded = true;
  }

  function moreRepos() {
    run(async () => {
      repoLimit += LIST_STEP;
      await loadRepos(activeId!);
    });
  }

  function moreEntries() {
    run(async () => {
      entryLimit += LIST_STEP;
      if (repoTab === "issues") await loadIssues(activeRepo!);
      else await loadPrs(activeRepo!, prState);
    });
  }

  /** Text für eine leere Liste. Nach einem Fehler ist sie nicht leer, sondern unbekannt. */
  function emptyText(list: Listing<unknown>, loaded: boolean, empty: string): string {
    if (list.items.length) return t("forges.noMatches");
    if (loaded) return empty;
    return busy ? t("common.loading") : t("forges.notLoaded");
  }

  function resetEntries() {
    entriesLoaded = false;
    activePr = null;
    entryLimit = LIST_STEP;
    entryQuery = "";
    pulls = none;
    issues = none;
  }

  const isCurrent = (account: string, repo: ForgeRepo) =>
    account === activeId && repo.full_name === activeRepo?.full_name;

  async function loadPrs(repo: ForgeRepo, state: PrState) {
    const account = activeId!;
    const list = await forge.pullRequests(account, repo.full_name, state, entryLimit);
    if (!isCurrent(account, repo) || state !== prState) return;
    pulls = list;
    entriesLoaded = true;
  }

  async function loadIssues(repo: ForgeRepo) {
    if (!supportsIssues) {
      issues = none;
      issuesUnsupported = true;
      return;
    }
    issuesUnsupported = false;
    const account = activeId!;
    const list = await forge.issues(account, repo.full_name, entryLimit);
    if (!isCurrent(account, repo)) return;
    issues = list;
    entriesLoaded = true;
  }

  async function selectRepo(repo: ForgeRepo) {
    activeRepo = repo;
    resetEntries();
    showNewPr = false;
    showNewIssue = false;
    if (repoTab === "issues") {
      await loadIssues(repo);
    } else {
      await loadPrs(repo, prState);
    }
  }

  function switchTab(tab: "prs" | "issues") {
    repoTab = tab;
    resetEntries();
    if (!activeRepo) return;
    run(() => (tab === "issues" ? loadIssues(activeRepo!) : loadPrs(activeRepo!, prState)));
  }

  function switchPrState(state: PrState) {
    prState = state;
    resetEntries();
    if (!activeRepo) return;
    run(() => loadPrs(activeRepo!, state));
  }

  function openPrDetail(pr: PullRequest) {
    run(async () => {
      activePr = await forge.prDetail(activeId!, activeRepo!.full_name, pr.number);
      commentBody = "";
    });
  }

  function sendComment() {
    if (!activePr || !commentBody.trim()) return;
    run(async () => {
      const num = activePr!.pr.number;
      await forge.prComment(activeId!, activeRepo!.full_name, num, commentBody.trim());
      commentBody = "";
      activePr = await forge.prDetail(activeId!, activeRepo!.full_name, num);
      notice = t("forges.commentSent");
    });
  }

  let mergeConfirmText = $state<string | null>(null);

  function mergePr() {
    if (!activePr) return;
    const methodLabel =
      mergeMethod === "squash"
        ? t("forges.mergeSquash")
        : mergeMethod === "rebase"
          ? t("forges.mergeRebase")
          : t("forges.mergeMerge");
    mergeConfirmText = t("forges.mergeConfirm", {
      pr: prs.prShort,
      number: String(activePr.pr.number),
      method: methodLabel,
    });
  }

  function confirmMergePr() {
    if (!activePr) return;
    mergeConfirmText = null;
    run(async () => {
      const num = activePr!.pr.number;
      await forge.prMerge(activeId!, activeRepo!.full_name, num, mergeMethod);
      activePr = null;
      await loadPrs(activeRepo!, prState);
      notice = t("forges.merged", { pr: prs.prShort, number: String(num) });
    });
  }

  function cloneActiveRepo() {
    if (!activeRepo || !activeId) return;
    run(async () => {
      const chosen = await open({ directory: true, title: t("forges.cloneDest") });
      if (!chosen || typeof chosen !== "string") return;
      const sep = chosen.endsWith("/") || chosen.endsWith("\\") ? "" : "/";
      const target = `${chosen}${sep}${repoDirName(activeRepo!.full_name)}`;
      const added = await forge.cloneRepo(activeId!, activeRepo!.clone_url, target, cloneRegister);
      if (added) {
        await workspace.load();
      }
      notice = t("forges.cloned", { path: target });
    });
  }

  function connect() {
    run(async () => {
      const url = form.addressLabel && baseUrl.trim() ? baseUrl.trim() : null;
      const user = form.needsEmail || form.needsUsername ? email.trim() : null;
      const added = await forge.addAccount(kind, url, user, token);
      token = "";
      baseUrl = "";
      email = "";
      showConnect = false;
      accounts = await forge.accounts();
      await selectAccount(added.account.id);
      notice = t("forges.connectedAs", { login: added.user.login });
    });
  }

  function disconnect(id: string) {
    run(async () => {
      await forge.removeAccount(id);
      if (activeId === id) {
        activeId = null;
        repos = none;
        activeRepo = null;
        activePr = null;
        pulls = none;
        issues = none;
      }
      await loadAccounts();
    });
  }

  function openNewPr() {
    showNewPr = true;
    prBase = activeRepo?.default_branch ?? "main";
  }

  function createPr() {
    run(async () => {
      const pr = await forge.createPullRequest(activeId!, activeRepo!.full_name, {
        title: prTitle,
        head: prHead,
        base: prBase,
        body: prBody,
      });
      prTitle = prHead = prBody = "";
      showNewPr = false;
      await loadPrs(activeRepo!, prState);
      notice = t("forges.prCreated", { pr: prs.prShort, number: String(pr.number) });
    });
  }

  function createNewIssue() {
    if (!activeRepo || !issueTitle.trim()) return;
    run(async () => {
      const labels = issueLabels
        .split(",")
        .map((l) => l.trim())
        .filter(Boolean);
      const created = await forge.createIssue(
        activeId!,
        activeRepo!.full_name,
        issueTitle.trim(),
        issueBody.trim(),
        labels,
      );
      issueTitle = issueBody = issueLabels = "";
      showNewIssue = false;
      await loadIssues(activeRepo!);
      notice = t("forges.issueCreated", { number: String(created.number) });
    });
  }

  run(loadAccounts);
</script>

{#snippet more(list: Listing<unknown>, limit: number, text: string, load: () => void)}
  {#if list.truncated}
    <div class="more" role="note">
      <span class="muted">{text}</span>
      {#if limit < MAX_LIST_LIMIT}
        <button class="secondary" onclick={load} disabled={busy}>{t("forges.loadMore")}</button>
      {/if}
    </div>
  {/if}
{/snippet}

<header>
  <h1>{t("forges.title")}</h1>
  <button class="secondary" onclick={() => (showConnect = !showConnect)} disabled={busy}>{t("forges.connectAccount")}</button>
</header>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if showConnect || (!busy && accounts.length === 0)}
  <section class="card form">
    <h2 style="margin-top: 0">{t("forges.connectTitle")}</h2>
    <label>{t("forges.service")}
      <select bind:value={kind}>
        <option value="git-hub">GitHub</option>
        <option value="gitlab">GitLab</option>
        <option value="gitea">Gitea / Forgejo</option>
        <option value="bitbucket">Bitbucket Cloud</option>
        <option value="bitbucket-server">Bitbucket Data Center</option>
        <option value="azure-devops">Azure DevOps</option>
      </select>
    </label>
    {#if form.addressLabel}
      <label>
        {form.addressLabel}
        <input type="text" placeholder={form.addressPlaceholder} bind:value={baseUrl} />
      </label>
    {/if}
    {#if form.needsUsername}
      <label>{t("forges.username")}
        <input type="text" autocomplete="username" placeholder={t("forges.usernamePlaceholder")} bind:value={email} />
      </label>
    {/if}
    {#if form.needsEmail}
      <label>{t("forges.email")}
        <input type="email" autocomplete="username" placeholder={t("forges.emailPlaceholder")} bind:value={email} />
      </label>
    {/if}
    <label>{t("forges.token")}
      <input type="password" autocomplete="off" bind:value={token} />
    </label>
    <p class="muted" style="margin: 0">{form.tokenHint} {t("forges.tokenStored")}</p>
    <p style="margin: 0">
      <button class="primary" onclick={connect} disabled={busy || !canConnect}>
        {t("forges.checkConnect")}
      </button>
    </p>
  </section>
{/if}

{#if accounts.length}
  <div class="split" style="margin-top: 16px">
    <section class="card">
      <div class="group-title"><span>{t("forges.accounts")}</span></div>
      <ul class="files">
        {#each accounts as account (account.id)}
          <li class:selected={account.id === activeId}>
            <button class="file-btn" title={account.id} onclick={() => run(() => selectAccount(account.id))}>
              <span class="name">{account.id}</span>
              <span class="kind">{kindName[account.kind]}</span>
            </button>
            <button class="icon-btn" title={t("forges.disconnect")} onclick={() => disconnect(account.id)}>×</button>
          </li>
        {/each}
      </ul>
      <div class="group-title"><span>{t("forges.repos", { n: visibleRepos.length })}</span></div>
      <div class="forge-filters">
        <input type="search" bind:value={repoQuery} placeholder={t("forges.searchRepos")} aria-label={t("forges.searchRepos")} />
        <div class="seg-row">
          <button class:active={visibility === "all"} onclick={() => (visibility = "all")}>{t("forges.visibilityAll")}</button>
          <button class:active={visibility === "private"} onclick={() => (visibility = "private")}>{t("forges.visibilityPrivate")}</button>
          <button class:active={visibility === "public"} onclick={() => (visibility = "public")}>{t("forges.visibilityPublic")}</button>
        </div>
      </div>
      <ul class="files">
        {#each visibleRepos as repo (repo.full_name)}
          <li class:selected={repo.full_name === activeRepo?.full_name}>
            <button class="file-btn" onclick={() => run(() => selectRepo(repo))}>
              <span class="name">{repo.full_name}</span>
              <span class="kind">{repo.private ? t("forges.private") : t("forges.public")}</span>
            </button>
          </li>
        {:else}
          <li class="muted">{emptyText(repos, reposLoaded, t("forges.noRepos"))}</li>
        {/each}
      </ul>
      {@render more(repos, repoLimit, t("forges.reposTruncated", { n: repos.items.length }), moreRepos)}
    </section>

    <section class="card">
      {#if activeRepo}
        <div class="row" style="justify-content: space-between; flex-wrap: wrap; gap: 8px">
          <div>
            <h2 style="margin: 0">{activeRepo.full_name}</h2>
            {#if activeRepo.description}<p class="muted" style="margin: 2px 0 0">{activeRepo.description}</p>{/if}
          </div>
          <div class="row" style="gap: 8px; flex-wrap: wrap">
            <label class="muted" style="display: flex; align-items: center; gap: 4px; font-size: 0.85em">
              <input type="checkbox" bind:checked={cloneRegister} />
              {t("forges.cloneAndOpen")}
            </label>
            <button class="secondary" onclick={cloneActiveRepo} disabled={busy || !activeRepo.clone_url}>{t("forges.clone")}</button>
          </div>
        </div>

        <div class="seg-row" style="margin-top: 12px">
          <button class:active={repoTab === "prs"} onclick={() => switchTab("prs")}>{t("forges.tabPrs", { pr: prs.prName })}</button>
          <button class:active={repoTab === "issues"} onclick={() => switchTab("issues")}>{t("forges.tabIssues")}</button>
        </div>

        {#if repoTab === "prs"}
          {#if activePr}
            <div class="pr-detail" style="margin-top: 12px">
              <button class="secondary" onclick={() => (activePr = null)}>{t("forges.backToList")}</button>
              <h3 style="margin: 12px 0 4px">#{activePr.pr.number} {activePr.pr.title}</h3>
              <p class="muted" style="margin: 0 0 8px">
                {activePr.pr.head} → {activePr.pr.base} · {activePr.pr.author}
                {#if activePr.mergeable === true} · <span class="badge ok">{t("forges.mergeableYes")}</span>{/if}
                {#if activePr.mergeable === false} · <span class="badge warn">{t("forges.mergeableNo")}</span>{/if}
              </p>
              <pre class="pr-body">{activePr.body || t("forges.noDescription")}</pre>

              {#if activePr.pr.state === "open"}
                <div class="row" style="margin-top: 12px; gap: 8px; flex-wrap: wrap">
                  <label class="muted">{t("forges.mergeMethod")}
                    <select bind:value={mergeMethod}>
                      <option value="merge">{t("forges.mergeMerge")}</option>
                      <option value="squash">{t("forges.mergeSquash")}</option>
                      {#if activeKind !== "gitlab"}<option value="rebase">{t("forges.mergeRebase")}</option>{/if}
                    </select>
                  </label>
                  <button class="primary" onclick={mergePr} disabled={busy}>{t("forges.mergeBtn")}</button>
                </div>
              {/if}

              <h4 style="margin: 16px 0 8px">{t("forges.comments", { n: activePr.comments.length })}</h4>
              <ul class="comment-list">
                {#each activePr.comments as c (c.id)}
                  <li>
                    <div class="muted" style="font-size: 0.85em">{c.author} · {c.created_at}</div>
                    <pre class="comment-body">{c.body}</pre>
                  </li>
                {:else}
                  <li class="muted">{t("forges.noComments")}</li>
                {/each}
              </ul>
              {#if activePr.comments_truncated}<p class="muted">{t("forges.commentsTruncated")}</p>{/if}
              <div class="form" style="margin-top: 10px">
                <textarea bind:value={commentBody} placeholder={t("forges.commentPlaceholder")} aria-label={t("forges.commentPlaceholder")}></textarea>
                <p style="margin: 0">
                  <button class="secondary" onclick={sendComment} disabled={busy || !commentBody.trim()}>{t("forges.sendComment")}</button>
                </p>
              </div>
            </div>
          {:else}
            <div class="row" style="justify-content: space-between; margin-top: 12px; flex-wrap: wrap; gap: 8px">
              <div class="seg-row">
                <button class:active={prState === "open"} onclick={() => switchPrState("open")}>{t("forges.stateOpen")}</button>
                <button class:active={prState === "closed"} onclick={() => switchPrState("closed")}>{t("forges.stateClosed")}</button>
                <button class:active={prState === "all"} onclick={() => switchPrState("all")}>{t("forges.stateAll")}</button>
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
                  <button class="primary" onclick={createPr} disabled={busy || !prTitle.trim() || !prHead.trim() || !prBase.trim()}>{t("forges.createPr", { pr: prs.prShort })}</button>
                </p>
              </div>
            {/if}
            <input class="entry-search" type="search" bind:value={entryQuery} placeholder={t("forges.searchPrs", { pr: prs.prName })} aria-label={t("forges.searchPrs", { pr: prs.prName })} />
            <ul class="log" style="margin-top: 12px">
              {#each visiblePulls as pr (pr.number)}
                <li>
                  <button class="pr-row" onclick={() => openPrDetail(pr)}>
                    <span class="sha">#{pr.number}</span>
                    <span class="summary">{pr.title}{pr.draft ? t("forges.draftSuffix") : ""}</span>
                    <span class="meta">{pr.head} → {pr.base} · {pr.author}</span>
                  </button>
                </li>
              {:else}
                <li class="muted">{emptyText(pulls, entriesLoaded, t(prState === "open" ? "forges.noPrs" : "forges.noPrsAny", { pr: prs.prName }))}</li>
              {/each}
            </ul>
            {@render more(pulls, entryLimit, t("forges.entriesTruncated", { n: pulls.items.length }), moreEntries)}
          {/if}
        {:else}
          <div class="row" style="justify-content: space-between; margin-top: 12px">
            <h3 style="margin: 0">{t("forges.openIssues", { repo: activeRepo.full_name })}</h3>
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
                  <button class="primary" onclick={createNewIssue} disabled={busy || !issueTitle.trim()}>{t("forges.createIssue")}</button>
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
                <li class="muted">{emptyText(issues, entriesLoaded, t("forges.noIssues"))}</li>
              {/each}
            </ul>
            {@render more(issues, entryLimit, t("forges.entriesTruncated", { n: issues.items.length }), moreEntries)}
          {/if}
        {/if}
      {:else}
        <p class="muted empty">{t("forges.pickRepo")}</p>
      {/if}
    </section>
  </div>
{/if}

<Dialog open={mergeConfirmText !== null} label={t("forges.mergeBtn")} onClose={() => (mergeConfirmText = null)}>
  <h3 style="margin-top: 0">{t("forges.mergeBtn")}</h3>
  <p>{mergeConfirmText}</p>
  <div class="row" style="justify-content: flex-end; margin-top: 16px">
    <button class="secondary" onclick={() => (mergeConfirmText = null)}>{t("common.cancel")}</button>
    <button class="primary" onclick={confirmMergePr} disabled={busy}>{t("forges.mergeBtn")}</button>
  </div>
</Dialog>

<style>
  .forge-filters {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 6px 0;
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
    font-size: 0.85em;
  }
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
    color: var(--fg);
    border-radius: 6px;
    cursor: pointer;
  }
  .seg-row button.active {
    background: var(--accent, #2563eb);
    color: #fff;
    border-color: var(--accent, #2563eb);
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
  .pr-body,
  .comment-body {
    white-space: pre-wrap;
    font-family: inherit;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 10px;
    margin: 6px 0;
  }
  .comment-list {
    list-style: none;
    padding: 0;
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
</style>
