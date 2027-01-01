<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { tick } from "svelte";
  import { t } from "#lib/i18n/index.svelte";
  import {
    diffLineClass,
    git,
    kindLabel,
    type BranchInfo,
    type CommitDetail as CommitDetailData,
    type CommitInfo,
    type CommitRules as CommitRulesData,
    type FileChange,
    type Leftover,
    type RepoInfo,
    type Remote,
    type StashEntry,
    type SyncState,
    sync,
  } from "#lib/git";
  import { diffLineTargets, openInEditor } from "#lib/files.svelte";
  import { pendingTask } from "#lib/pendingTask.svelte";
  import type { Section } from "#lib/projects.svelte";
  import SyncBar from "./git/SyncBar.svelte";
  import ConflictEditor from "./git/ConflictEditor.svelte";
  import Markers from "./git/Markers.svelte";
  import RemotesPanel from "./git/RemotesPanel.svelte";
  import CommitDetail from "./git/CommitDetail.svelte";
  import CommitGraph from "./git/CommitGraph.svelte";
  import CommitRules from "./git/CommitRules.svelte";
  import HuntPanel from "./git/HuntPanel.svelte";
  import StashPanel from "./git/StashPanel.svelte";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016).
  let { repo, onNavigate }: { repo: string; onNavigate?: (section: Section) => void } = $props();
  const repoPath = $derived(repo);
  let info = $state<RepoInfo | null>(null);
  let changes = $state<FileChange[]>([]);
  let branches = $state<BranchInfo[]>([]);
  let last = $state<CommitInfo | null>(null);
  let graphStamp = $state(0);
  let syncState = $state<SyncState | null>(null);
  let remotes = $state<Remote[]>([]);
  let stashes = $state<StashEntry[]>([]);
  let selected = $state<{ path: string; staged: boolean } | null>(null);
  let diffText = $state("");
  let message = $state("");
  let rules = $state<CommitRulesData | null>(null);
  let amend = $state(false);
  let confirmDiscard = $state<string | null>(null);
  let selectedCommit = $state<CommitDetailData | null>(null);
  let detailBox = $state<HTMLElement | null>(null);
  let newBranch = $state("");
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);

  const conflicted = $derived(new Set(syncState?.conflicts ?? []));
  const staged = $derived(changes.filter((c) => c.staged && !conflicted.has(c.path)));
  const unstaged = $derived(changes.filter((c) => c.unstaged && !conflicted.has(c.path)));
  const diffLines = $derived(diffText ? diffText.split("\n") : []);
  const diffTargets = $derived(diffLineTargets(diffText));
  const selectedDeleted = $derived.by(() => {
    const change = changes.find((c) => c.path === selected?.path);
    return (selected?.staged ? change?.staged : change?.unstaged) === "deleted";
  });

  /** Öffnet die Datei im Editor, auf Wunsch an einer Zeile aus dem Diff. */
  function openFile(line = 1) {
    if (!selected || !info) return;
    openInEditor(repoPath, `${info.root.replace(/\/$/, "")}/${selected.path}`, line);
  }

  async function run(action: () => Promise<void>, success?: string) {
    busy = true;
    error = null;
    notice = null;
    try {
      await action();
      if (success) notice = success;
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function refresh() {
    if (!repoPath) return;
    const path = repoPath;
    info = await git.open(path);
    let newest: CommitInfo[];
    [changes, branches, newest, syncState, remotes, stashes, rules] = await Promise.all([
      git.status(path),
      git.branches(path),
      git.log(path, 1),
      sync.state(path),
      sync.remotes(path),
      git.stashList(path).catch(() => []),
      git.commitRules(path).catch(() => null),
    ]);
    last = newest[0] ?? null;
    graphStamp++;
    selected = followSelection(selected, changes);
    await loadDiff();
  }

  /** Hält die Auswahl, auch wenn die Datei zwischen Index und Arbeitsverzeichnis wechselt. */
  function followSelection(
    current: { path: string; staged: boolean } | null,
    list: FileChange[],
  ): { path: string; staged: boolean } | null {
    if (!current) return null;
    const change = list.find((c) => c.path === current.path);
    if (!change) return null;
    const side = current.staged ? change.staged : change.unstaged;
    return side ? current : { path: current.path, staged: !current.staged };
  }

  async function loadDiff() {
    diffText = selected && repoPath ? await git.diff(repoPath, selected.path, selected.staged) : "";
  }

  function select(path: string, isStaged: boolean) {
    selected = { path, staged: isStaged };
    run(loadDiff);
  }

  const stage = (files: string[]) => run(async () => { await git.stage(repoPath!, files); await refresh(); });
  const unstage = (files: string[]) => run(async () => { await git.unstage(repoPath!, files); await refresh(); });

  function discard(path: string) {
    if (confirmDiscard !== path) {
      confirmDiscard = path;
      return;
    }
    confirmDiscard = null;
    run(async () => {
      await git.discard(repoPath, path);
      await refresh();
      notice = t("git.discarded", { path });
    });
  }

  function toggleAmend(checked: boolean) {
    amend = checked;
    if (checked && !message.trim() && last) {
      message = last.summary;
    }
  }

  function commit() {
    run(async () => {
      if (amend) {
        const id = await git.amend(repoPath, message);
        message = "";
        amend = false;
        await refresh();
        notice = t("git.amended", { id: id.slice(0, 7) });
      } else {
        const id = await git.commit(repoPath, message);
        message = "";
        await refresh();
        notice = t("git.commitCreated", { id: id.slice(0, 7) });
      }
    });
  }

  /** Konfliktzeichen, die der Commit `sha` mitbrächte. */
  let markers = $state<{ sha: string; found: Leftover[] } | null>(null);

  function cherryPick(sha: string, accepted: Leftover[]) {
    runSync(async () => {
      markers = null;
      const outcome = await sync.cherryPick(repoPath, sha, accepted);
      switch (outcome.outcome) {
        case "done":
          return t("git.cherryPickDone", { sha: sha.slice(0, 7) });
        case "conflicts":
          return t("conflict.needDecision", { count: outcome.files.length });
        case "markers":
          markers = { sha, found: outcome.found };
          return;
        default:
          return t("sync.upToDate");
      }
    });
  }

  function openCommit(entry: CommitInfo) {
    if (selectedCommit?.id === entry.id) selectedCommit = null;
    else showCommit(entry);
  }

  function showCommit(entry: CommitInfo) {
    run(async () => {
      selectedCommit = await git.commitDetail(repoPath, entry.id);
      await tick();
      detailBox?.scrollIntoView({ block: "nearest" });
    });
  }

  function toSession(task: string) {
    pendingTask.set(repoPath, task);
    onNavigate?.("Sitzungen");
  }

  function askAgentResolve() {
    run(async () => {
      const brief = await sync.conflictBrief(repoPath);
      toSession(brief);
    });
  }

  function switchTo(event: Event) {
    const select = event.target as HTMLSelectElement;
    const name = select.value;
    run(async () => {
      try {
        await git.switchBranch(repoPath!, name);
      } catch (err) {
        // Die Auswahl zeigt wieder, was wirklich aktiv ist.
        select.value = branches.find((b) => b.is_head)?.name ?? "";
        throw err;
      }
      await refresh();
    }, t("git.switched", { name }));
  }

  function createBranch() {
    const name = newBranch.trim();
    run(async () => {
      await git.createBranch(repoPath!, name, true);
      newBranch = "";
      await refresh();
    }, t("git.branchCreated", { name }));
  }

  /** Für Abgleich, Remotes, Stash und Konflikte: Aktion ausführen, Meldung zeigen, neu laden. */
  function runSync(action: () => Promise<string | void>) {
    run(async () => {
      let message: string | void;
      try {
        message = await action();
      } finally {
        await refresh();
      }
      if (message) notice = message;
    });
  }

  run(refresh);
</script>

<header>
  <h1>{t("git.title")}</h1>
</header>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if !info}
  {#if !busy}
    <section class="card empty">
      <p><strong>{t("git.noRepo")}</strong></p>
      <p class="muted"><Pointed text={t("git.noRepoText")} /></p>
    </section>
  {/if}
{:else}
  <div class="toolbar">
    <select aria-label={t("git.branch")} onchange={switchTo} disabled={busy || branches.length === 0}>
      {#each branches as branch (branch.name)}
        <option value={branch.name} selected={branch.is_head}>
          {branch.name}{branch.ahead || branch.behind ? ` (↑${branch.ahead} ↓${branch.behind})` : ""}
        </option>
      {:else}
        <option>{info.head_branch ?? t("git.noBranch")}</option>
      {/each}
    </select>
    <input type="text" placeholder={t("git.newBranchPlaceholder")} bind:value={newBranch} aria-label={t("git.newBranch")} />
    <button class="secondary" onclick={createBranch} disabled={busy || !newBranch.trim()}>{t("git.create")}</button>
    <button class="secondary" onclick={() => run(refresh)} disabled={busy}>{t("common.refresh")}</button>
    <span class="path" title={info.root}>{info.root}</span>
  </div>

  {#if syncState}
    {#if syncState.operation !== "none"}
      <ConflictEditor repo={repoPath} status={syncState} {busy} run={runSync} onAskAgent={onNavigate ? askAgentResolve : undefined} />
    {/if}
    <SyncBar repo={repoPath} status={syncState} {branches} {busy} run={runSync} />
  {/if}

  <div class="split">
    <section class="card">
      <div class="group-title">
        <span>{t("git.staged", { n: staged.length })}</span>
        {#if staged.length}<button onclick={() => unstage(staged.map((c) => c.path))}>{t("git.unstageAll")}</button>{/if}
      </div>
      <ul class="files">
        {#each staged as change (change.path)}
          <li class={{ selected: selected?.path === change.path && selected.staged }}>
            <button class="icon-btn" title={t("git.unstage")} onclick={() => unstage([change.path])}>−</button>
            <button class="file-btn" onclick={() => select(change.path, true)}>
              <span class="name">{change.path}</span>
              <span class="kind">{kindLabel[change.staged!]}</span>
            </button>
          </li>
        {:else}
          <li class="muted">{t("git.nothingStaged")}</li>
        {/each}
      </ul>

      <div class="group-title">
        <span>{t("git.changes", { n: unstaged.length })}</span>
        {#if unstaged.length}<button onclick={() => stage(unstaged.map((c) => c.path))}>{t("git.stageAll")}</button>{/if}
      </div>
      <ul class="files">
        {#each unstaged as change (change.path)}
          <li class={{ selected: selected?.path === change.path && !selected.staged }}>
            <button class="icon-btn" title={t("git.stage")} onclick={() => stage([change.path])}>+</button>
            <button class="file-btn" onclick={() => select(change.path, false)}>
              <span class="name">{change.path}</span>
              <span class="kind">{kindLabel[change.unstaged!]}</span>
            </button>
            {#if confirmDiscard === change.path}
              <button class="ui-btn danger mini-btn" onclick={() => discard(change.path)} disabled={busy}>{t("git.discardConfirm")}</button>
              <button class="icon-btn" title={t("common.cancel")} onclick={() => (confirmDiscard = null)}>×</button>
            {:else}
              <button class="icon-btn" title={t("git.discard")} onclick={() => discard(change.path)} disabled={busy}>↺</button>
            {/if}
          </li>
        {:else}
          <li class="muted">{t("git.clean")}</li>
        {/each}
      </ul>

      <div class="group-title"><span>{t("git.commit")}</span></div>
      <textarea placeholder={t("git.messagePlaceholder")} bind:value={message} aria-label={t("git.messageLabel")}></textarea>
      <label class="amend-row">
        <input type="checkbox" checked={amend} onchange={(e) => toggleAmend(e.currentTarget.checked)} disabled={busy || !last || (syncState?.operation ?? "none") !== "none"} />
        <span>{t("git.amend")}</span>
      </label>
      <p style="margin: 8px 0 0">
        <button class="primary" onclick={commit} disabled={busy || (!amend && !staged.length) || !message.trim() || (syncState?.operation ?? "none") !== "none"}>
          {amend ? t("git.amendButton") : t("git.commitOn", { branch: info.head_branch ?? "HEAD" })}
        </button>
      </p>
      {#if rules}<CommitRules {rules} />{/if}
    </section>

    <section class="card" style="padding: 0; overflow: hidden">
      {#if selected}
        <div class="group-title" style="margin: 0; padding: 12px 14px; border-bottom: 1px solid #e4e4e7">
          <span>{selected.path} · {selected.staged ? t("git.stagedShort") : t("git.workdir")}</span>
          {#if !selectedDeleted}<button onclick={() => openFile()} title={t("git.openInEditorHint")}>{t("git.openInEditor")}</button>{/if}
        </div>
        <pre class="diff">{#each diffLines as line, index (index)}{#if diffTargets[index] !== null && !selectedDeleted}<button class="diff-line {diffLineClass(line)}" title={t("git.openLine", { line: diffTargets[index] ?? 1 })} ondblclick={() => openFile(diffTargets[index] ?? 1)}>{line || " "}</button>{:else}<span class={diffLineClass(line)}>{line || " "}</span>{/if}{/each}</pre>
      {:else}
        <p class="muted empty">{t("git.pickFile")}</p>
      {/if}
    </section>
  </div>

  <h2>{t("stash.title")}</h2>
  <StashPanel repo={repoPath} {stashes} {busy} hasChanges={changes.length > 0} run={runSync} />

  <h2>{t("git.history")}</h2>
  <HuntPanel project={repoPath} onShow={showCommit} onTask={onNavigate ? toSession : undefined} />
  <section class="card" style="padding: 0; overflow: hidden">
    {#if last}
      <CommitGraph repo={repoPath} stamp={graphStamp} selected={selectedCommit?.id ?? null} onOpen={openCommit} />
    {:else}
      <p class="muted empty">{t("git.noCommits")}</p>
    {/if}
  </section>

  {#if selectedCommit}
    <div bind:this={detailBox}>
    <CommitDetail
      repo={repoPath}
      root={info.root}
      detail={selectedCommit}
      {busy}
      onCherryPick={(sha) => cherryPick(sha, [])}
      onClose={() => (selectedCommit = null)}
    />
    {#if markers?.sha === selectedCommit.id}
      {const { sha, found } = $derived(markers)}
      <Markers {found} {busy} onAccept={() => cherryPick(sha, found)} />
    {/if}
    </div>
  {/if}

  <h2>Remotes</h2>
  <RemotesPanel repo={repoPath} {remotes} {busy} run={runSync} />
{/if}

<style>
  .amend-row { display: flex; align-items: center; gap: 6px; font-size: 12.5px; color: var(--text-muted); margin-top: 8px; cursor: pointer; }
  .mini-btn { padding: 1px 6px; font-size: 11px; }
</style>
