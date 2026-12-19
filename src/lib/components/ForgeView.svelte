<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import {
    forge,
    kindForm,
    kindName,
    type Account,
    type ForgeKind,
    type ForgeRepo,
    type PullRequest,
  } from "$lib/forge";

  let accounts = $state<Account[]>([]);
  let activeId = $state<string | null>(null);
  let repos = $state<ForgeRepo[]>([]);
  let activeRepo = $state<ForgeRepo | null>(null);
  let pulls = $state<PullRequest[]>([]);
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
  const canConnect = $derived(
    !!token.trim() && (!form.addressRequired || !!baseUrl.trim()) && (!(form.needsEmail || form.needsUsername) || !!email.trim()),
  );

  let showNewPr = $state(false);
  let prTitle = $state("");
  let prHead = $state("");
  let prBase = $state("");
  let prBody = $state("");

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
    pulls = [];
    repos = await forge.repos(id);
  }

  async function selectRepo(repo: ForgeRepo) {
    activeRepo = repo;
    showNewPr = false;
    pulls = await forge.pullRequests(activeId!, repo.full_name, "open");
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
        repos = [];
        activeRepo = null;
        pulls = [];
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
      await selectRepo(activeRepo!);
      notice = t("forges.prCreated", { pr: prs.prShort, number: String(pr.number) });
    });
  }

  run(loadAccounts);
</script>

<header>
  <h1>{t("forges.title")}</h1>
  <button class="secondary" onclick={() => (showConnect = !showConnect)} disabled={busy}>{t("forges.connectAccount")}</button>
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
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
      <div class="group-title"><span>{t("forges.repos", { n: repos.length })}</span></div>
      <ul class="files">
        {#each repos as repo (repo.full_name)}
          <li class:selected={repo.full_name === activeRepo?.full_name}>
            <button class="file-btn" onclick={() => run(() => selectRepo(repo))}>
              <span class="name">{repo.full_name}</span>
              <span class="kind">{repo.private ? t("forges.private") : t("forges.public")}</span>
            </button>
          </li>
        {:else}
          <li class="muted">{t("forges.noRepos")}</li>
        {/each}
      </ul>
    </section>

    <section class="card">
      {#if activeRepo}
        <div class="row" style="justify-content: space-between">
          <h2 style="margin: 0">{t("forges.openPrs", { pr: prs.prName, repo: activeRepo.full_name })}</h2>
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
        <ul class="log" style="margin-top: 12px">
          {#each pulls as pr (pr.number)}
            <li>
              <span class="sha">#{pr.number}</span>
              <span class="summary">{pr.title}{pr.draft ? t("forges.draftSuffix") : ""}</span>
              <span class="meta">{pr.head} → {pr.base} · {pr.author}</span>
            </li>
          {:else}
            <li class="muted">{t("forges.noPrs", { pr: prs.prName })}</li>
          {/each}
        </ul>
      {:else}
        <p class="muted empty">{t("forges.pickRepo")}</p>
      {/if}
    </section>
  </div>
{/if}
