<script lang="ts">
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
      notice = `Verbunden als ${added.user.login}.`;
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
      notice = `${prs.prShort} #${pr.number} erstellt.`;
    });
  }

  run(loadAccounts);
</script>

<header>
  <h1>Git-Dienste</h1>
  <button class="secondary" onclick={() => (showConnect = !showConnect)} disabled={busy}>Konto verbinden …</button>
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if showConnect || (!busy && accounts.length === 0)}
  <section class="card form">
    <h2 style="margin-top: 0">Konto verbinden</h2>
    <label>Dienst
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
      <label>Benutzername
        <input type="text" autocomplete="username" placeholder="dein Anmeldename" bind:value={email} />
      </label>
    {/if}
    {#if form.needsEmail}
      <label>E-Mail-Adresse des Kontos
        <input type="email" autocomplete="username" placeholder="du@example.org" bind:value={email} />
      </label>
    {/if}
    <label>Zugangstoken
      <input type="password" autocomplete="off" bind:value={token} />
    </label>
    <p class="muted" style="margin: 0">{form.tokenHint} Es wird geprüft und nur im Schlüsselbund deines Systems gespeichert.</p>
    <p style="margin: 0">
      <button class="primary" onclick={connect} disabled={busy || !canConnect}>
        Prüfen und verbinden
      </button>
    </p>
  </section>
{/if}

{#if accounts.length}
  <div class="split" style="margin-top: 16px">
    <section class="card">
      <div class="group-title"><span>Konten</span></div>
      <ul class="files">
        {#each accounts as account (account.id)}
          <li class:selected={account.id === activeId}>
            <button class="file-btn" title={account.id} onclick={() => run(() => selectAccount(account.id))}>
              <span class="name">{account.id}</span>
              <span class="kind">{kindName[account.kind]}</span>
            </button>
            <button class="icon-btn" title="Trennen" onclick={() => disconnect(account.id)}>×</button>
          </li>
        {/each}
      </ul>
      <div class="group-title"><span>Repositories ({repos.length})</span></div>
      <ul class="files">
        {#each repos as repo (repo.full_name)}
          <li class:selected={repo.full_name === activeRepo?.full_name}>
            <button class="file-btn" onclick={() => run(() => selectRepo(repo))}>
              <span class="name">{repo.full_name}</span>
              <span class="kind">{repo.private ? "privat" : "öffentlich"}</span>
            </button>
          </li>
        {:else}
          <li class="muted">Keine Repositories</li>
        {/each}
      </ul>
    </section>

    <section class="card">
      {#if activeRepo}
        <div class="row" style="justify-content: space-between">
          <h2 style="margin: 0">Offene {prs.prName} · {activeRepo.full_name}</h2>
          <button class="secondary" onclick={openNewPr} disabled={busy}>Neuer {prs.prShort}</button>
        </div>
        {#if showNewPr}
          <div class="form" style="margin-top: 12px">
            <input type="text" placeholder="Titel, z. B. feat: neue Ansicht" bind:value={prTitle} aria-label="Titel" />
            <div class="row">
              <input type="text" placeholder="von Branch" bind:value={prHead} aria-label="Quell-Branch" />
              <span class="muted">→</span>
              <input type="text" placeholder="nach Branch" bind:value={prBase} aria-label="Ziel-Branch" />
            </div>
            <textarea placeholder="Beschreibung" bind:value={prBody} aria-label="Beschreibung"></textarea>
            <p style="margin: 0">
              <button class="primary" onclick={createPr} disabled={busy || !prTitle.trim() || !prHead.trim() || !prBase.trim()}>{prs.prShort} erstellen</button>
            </p>
          </div>
        {/if}
        <ul class="log" style="margin-top: 12px">
          {#each pulls as pr (pr.number)}
            <li>
              <span class="sha">#{pr.number}</span>
              <span class="summary">{pr.title}{pr.draft ? " (Entwurf)" : ""}</span>
              <span class="meta">{pr.head} → {pr.base} · {pr.author}</span>
            </li>
          {:else}
            <li class="muted">Keine offenen {prs.prName}</li>
          {/each}
        </ul>
      {:else}
        <p class="muted empty">Wähle links ein Repository.</p>
      {/if}
    </section>
  </div>
{/if}
