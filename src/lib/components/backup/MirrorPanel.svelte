<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { backup, badge, mirrorHealth, type Mirror, type ProjectState } from "#lib/backup";
  import { forge, MAX_LIST_LIMIT, kindName, type Account, type ForgeKind, type ForgeRepo } from "#lib/forge";
  import { relativeTime } from "#lib/git";
  import { t, said } from "#lib/i18n/index.svelte";

  let {
    project,
    running,
    paused,
    onChanged,
    onNavigate,
  }: {
    project: ProjectState;
    running: string[];
    paused: boolean;
    onChanged: () => Promise<void>;
    onNavigate: (section: "Dienste") => void;
  } = $props();

  // Diese Dienste brauchen zum Anlegen Angaben, die DEVwerft nicht kennt.
  const canCreate = (kind: ForgeKind) => kind === "git-hub" || kind === "gitea" || kind === "gitlab";

  let open = $state(false);
  let accounts = $state<Account[] | null>(null);
  let accountId = $state("");
  let mode = $state<"new" | "existing">("new");
  let repos = $state<ForgeRepo[] | null>(null);
  let repoName = $state("");
  let publicOk = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let removing = $state<Mirror | null>(null);

  const account = $derived(accounts?.find((a) => a.id === accountId) ?? null);
  const repo = $derived(repos?.find((r) => r.full_name === repoName) ?? null);
  const ready = $derived(!!account && (mode === "new" || (!!repo && (repo.private || publicOk))));

  async function attempt(work: () => Promise<unknown>) {
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    }
    await onChanged();
  }

  async function show() {
    open = true;
    error = null;
    try {
      accounts = await forge.accounts();
      if (accounts.length) await choose(accounts[0].id);
    } catch (err) {
      error = String(err);
    }
  }

  async function choose(id: string) {
    accountId = id;
    repos = null;
    repoName = "";
    publicOk = false;
    mode = account && canCreate(account.kind) ? "new" : "existing";
    if (mode === "existing") await loadRepos();
  }

  async function loadRepos() {
    const id = accountId;
    try {
      const list = await forge.repos(id, MAX_LIST_LIMIT);
      if (id === accountId) repos = list.items;
    } catch (err) {
      error = String(err);
    }
  }

  async function add() {
    busy = true;
    await attempt(async () => {
      await backup.addMirror(project.path, accountId, mode === "new" ? null : repoName);
      open = false;
    });
    busy = false;
  }
</script>

<div class="panel">
  <div class="head">
    <h3>{t("mirror.title")}</h3>
    <button class="ui-btn" onclick={show}>{t("mirror.add")}</button>
  </div>
  <p class="ui-muted small">{t("mirror.text")}</p>
  {#if error && !open}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if paused && project.mirrors.some((m) => m.enabled)}<p class="small">{t("mirror.paused")}</p>{/if}
  <ul>
    {#each project.mirrors as mirror (mirror.id)}
      {const state = $derived(mirrorHealth(mirror))}
      {const active = $derived(running.includes(mirror.id))}
      <li>
        <div class="line">
          <span class="grow">
            <strong>{mirror.repo}</strong>
            <span class="ui-muted small">{mirror.account_id}{mirror.last_ok ? ` · ${relativeTime(mirror.last_ok)}` : ""}</span>
          </span>
          <span class="ui-badge {active ? 'ui-neutral' : badge[state]}">{active ? t("mirror.going") : t(`mirror.health.${state}`)}</span>
          <label class="check">
            <input
              type="checkbox"
              checked={mirror.enabled}
              onchange={(e) => {
                const on = e.currentTarget.checked;
                attempt(() => backup.setMirrorEnabled(project.path, mirror.id, on));
              }}
            />
            {t("mirror.enabled")}
          </label>
          <button class="ui-btn" disabled={active} onclick={() => attempt(() => backup.runMirror(project.path, mirror.id))}>{t("mirror.run")}</button>
          <button class="ui-btn" onclick={() => (removing = mirror)}>{t("common.remove")}</button>
        </div>
        {#if mirror.error}<p class="problem small"><Pointed text={said(mirror.error)} /></p>{/if}
        {#if mirror.conflicts.length}<p class="problem small">{t("mirror.conflict", { names: mirror.conflicts.join(", ") })}</p>{/if}
      </li>
    {/each}
  </ul>
</div>

<Dialog {open} label={t("mirror.addTitle", { name: project.name })} onClose={() => !busy && (open = false)}>
  <h2>{t("mirror.addTitle", { name: project.name })}</h2>
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if accounts?.length === 0}
    <p>{t("mirror.noAccounts")}</p>
    <div class="buttons">
      <button class="ui-btn" onclick={() => (open = false)}>{t("common.cancel")}</button>
      <button class="ui-btn primary" onclick={() => onNavigate("Dienste")}>{t("mirror.toForges")}</button>
    </div>
  {:else if accounts}
    <div class="form">
      <label>
        {t("mirror.account")}
        <select value={accountId} disabled={busy} onchange={(e) => choose(e.currentTarget.value)}>
          {#each accounts as a (a.id)}<option value={a.id}>{kindName[a.kind]} · {a.id}</option>{/each}
        </select>
      </label>
      {#if account && canCreate(account.kind)}
        <fieldset disabled={busy}>
          <legend>{t("mirror.target")}</legend>
          <label class="check"><input type="radio" bind:group={mode} value="new" /> {t("mirror.new")}</label>
          <label class="check"><input type="radio" bind:group={mode} value="existing" onchange={loadRepos} /> {t("mirror.existing")}</label>
        </fieldset>
      {:else}
        <p class="ui-muted small">{t("mirror.noNew")}</p>
      {/if}
      {#if mode === "existing"}
        <label>
          {t("mirror.pick")}
          <select bind:value={repoName} disabled={busy || !repos} onchange={() => (publicOk = false)}>
            <option value="">{repos ? "–" : t("common.loading")}</option>
            {#each repos ?? [] as r (r.full_name)}<option value={r.full_name}>{r.full_name}</option>{/each}
          </select>
        </label>
        {#if repo && !repo.private}
          <div class="notice warn">{t("mirror.public")}</div>
          <label class="check"><input type="checkbox" bind:checked={publicOk} /> {t("mirror.publicOk")}</label>
        {/if}
      {/if}
    </div>
    <div class="buttons">
      <button class="ui-btn" disabled={busy} onclick={() => (open = false)}>{t("common.cancel")}</button>
      <button class="ui-btn primary" disabled={busy || !ready} onclick={add}>{busy ? t("mirror.going") : t("mirror.go")}</button>
    </div>
  {:else if !error}
    <p class="ui-muted">{t("common.loading")}</p>
  {/if}
</Dialog>

<Dialog open={!!removing} label={t("mirror.removeTitle")} onClose={() => (removing = null)}>
  <h2>{t("mirror.removeTitle")}</h2>
  <p>{t("mirror.removeText", { repo: removing?.repo ?? "" })}</p>
  <div class="buttons">
    <button class="ui-btn" onclick={() => (removing = null)}>{t("common.cancel")}</button>
    <button
      class="ui-btn primary"
      onclick={() => {
        const id = removing?.id;
        removing = null;
        if (id) attempt(() => backup.removeMirror(project.path, id));
      }}>{t("common.remove")}</button
    >
  </div>
</Dialog>

<style>
  .head, .line { display: flex; align-items: center; gap: 10px; }
  .head { justify-content: space-between; }
  .line { flex-wrap: wrap; }
  h2 { margin: 0 0 12px; }
  h3 { font-size: 13px; margin: 0; }
  p { margin: 6px 0; }
  ul { list-style: none; margin: 8px 0 0; padding: 0; }
  li { padding: 8px 0; border-top: 1px solid var(--border); }
  .grow { flex: 1; min-width: 180px; display: flex; flex-direction: column; overflow-wrap: anywhere; }
  .small { font-size: 12px; }
  .problem { color: var(--err-fg); }
  fieldset { border: 0; margin: 0; padding: 0; display: grid; gap: 6px; }
  legend { font-weight: 500; padding: 0; margin-bottom: 4px; }
  .form .check, .check { display: flex; flex-direction: row; align-items: center; gap: 6px; font-weight: 400; cursor: pointer; }
  .notice.warn { background: var(--warn-bg); color: var(--warn-fg); margin: 0; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 18px; }
</style>
