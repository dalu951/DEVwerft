<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { t } from "#lib/i18n/index.svelte";
  import {
    forge,
    kindForm,
    LIST_STEP,
    repoDirName,
    type Account,
    type ForgeKind,
    type ForgeRepo,
    type Issue,
    type Listing,
    type MergeMethod,
    type NewPullRequest,
    type PrState,
    type PullRequest,
    type PullRequestDetail,
  } from "#lib/forge";
  import { workspace } from "#lib/projects.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import ForgeConnectForm from "#lib/components/forge/ForgeConnectForm.svelte";
  import ForgeSidebar from "#lib/components/forge/ForgeSidebar.svelte";
  import ForgePrDetail from "#lib/components/forge/ForgePrDetail.svelte";
  import ForgePrList from "#lib/components/forge/ForgePrList.svelte";
  import ForgeIssuesList from "#lib/components/forge/ForgeIssuesList.svelte";

  let accounts = $state<Account[]>([]);
  let activeId = $state<string | null>(null);
  const none = { items: [], truncated: false };
  let repos = $state<Listing<ForgeRepo>>(none);
  let reposLoaded = $state(false);
  let repoLimit = $state(LIST_STEP);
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
  let showNewPr = $state(false);
  let showNewIssue = $state(false);
  let commentBody = $state("");
  let mergeMethod = $state<MergeMethod>("merge");
  let cloneRegister = $state(true);
  let mergeConfirmText = $state<string | null>(null);

  const activeKind = $derived(accounts.find((a) => a.id === activeId)?.kind ?? "git-hub");
  const prs = $derived(kindForm[activeKind]);
  const supportsIssues = $derived(activeKind !== "bitbucket" && activeKind !== "bitbucket-server");

  async function runAction(action: () => Promise<void>): Promise<boolean> {
    busy = true;
    error = null;
    notice = null;
    try {
      await action();
      return true;
    } catch (err) {
      error = String(err);
      return false;
    } finally {
      busy = false;
    }
  }

  function run(action: () => Promise<void>) {
    void runAction(action);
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

  function connect(data: {
    kind: ForgeKind;
    baseUrl: string | null;
    username: string | null;
    token: string;
  }): Promise<boolean> {
    return runAction(async () => {
      const added = await forge.addAccount(data.kind, data.baseUrl, data.username, data.token);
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

  function createPr(prInput: NewPullRequest): Promise<boolean> {
    return runAction(async () => {
      const pr = await forge.createPullRequest(activeId!, activeRepo!.full_name, prInput);
      await loadPrs(activeRepo!, prState);
      notice = t("forges.prCreated", { pr: prs.prShort, number: String(pr.number) });
    });
  }

  function createNewIssue(data: { title: string; body: string; labels: string[] }): Promise<boolean> {
    if (!activeRepo) return Promise.resolve(false);
    return runAction(async () => {
      const created = await forge.createIssue(
        activeId!,
        activeRepo!.full_name,
        data.title,
        data.body,
        data.labels,
      );
      await loadIssues(activeRepo!);
      notice = t("forges.issueCreated", { number: String(created.number) });
    });
  }

  run(loadAccounts);
</script>

<header>
  <h1>{t("forges.title")}</h1>
  <button class="secondary" onclick={() => (showConnect = !showConnect)} disabled={busy}>{t("forges.connectAccount")}</button>
</header>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if showConnect || (!busy && accounts.length === 0)}
  <ForgeConnectForm {busy} onConnect={connect} />
{/if}

{#if accounts.length}
  <div class="split" style="margin-top: 16px">
    <ForgeSidebar
      {accounts}
      {activeId}
      {repos}
      {reposLoaded}
      {repoLimit}
      {activeRepo}
      {busy}
      onSelectAccount={(id) => run(() => selectAccount(id))}
      onDisconnect={disconnect}
      onSelectRepo={(repo) => run(() => selectRepo(repo))}
      onLoadMoreRepos={moreRepos}
    />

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
          <button class={{ active: repoTab === "prs" }} onclick={() => switchTab("prs")}>{t("forges.tabPrs", { pr: prs.prName })}</button>
          <button class={{ active: repoTab === "issues" }} onclick={() => switchTab("issues")}>{t("forges.tabIssues")}</button>
        </div>

        {#if repoTab === "prs"}
          {#if activePr}
            <ForgePrDetail
              {activePr}
              allowRebase={activeKind !== "gitlab"}
              {busy}
              bind:mergeMethod
              bind:commentBody
              onBack={() => (activePr = null)}
              onMerge={mergePr}
              onSendComment={sendComment}
            />
          {:else}
            <ForgePrList
              {prs}
              {prState}
              {pulls}
              {entriesLoaded}
              {entryLimit}
              defaultBranch={activeRepo.default_branch}
              {busy}
              bind:entryQuery
              bind:showNewPr
              onSwitchState={switchPrState}
              onOpenDetail={openPrDetail}
              onCreatePr={createPr}
              onLoadMore={moreEntries}
            />
          {/if}
        {:else}
          <ForgeIssuesList
            repoName={activeRepo.full_name}
            {issuesUnsupported}
            {issues}
            {entriesLoaded}
            {entryLimit}
            {busy}
            bind:entryQuery
            bind:showNewIssue
            onCreateIssue={createNewIssue}
            onLoadMore={moreEntries}
          />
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
