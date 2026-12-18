<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import {
    git,
    kindLabel,
    relativeTime,
    type BranchInfo,
    type CommitInfo,
    type FileChange,
    type RepoInfo,
  } from "$lib/git";

  const STORAGE_KEY = "devwerft.lastRepo";

  const initialRepo = localStorage.getItem(STORAGE_KEY);
  let repoPath = $state<string | null>(initialRepo);
  let info = $state<RepoInfo | null>(null);
  let changes = $state<FileChange[]>([]);
  let branches = $state<BranchInfo[]>([]);
  let history = $state<CommitInfo[]>([]);
  let selected = $state<{ path: string; staged: boolean } | null>(null);
  let diffText = $state("");
  let message = $state("");
  let newBranch = $state("");
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);

  const staged = $derived(changes.filter((c) => c.staged));
  const unstaged = $derived(changes.filter((c) => c.unstaged));
  const diffLines = $derived(diffText ? diffText.split("\n") : []);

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
    [changes, branches, history] = await Promise.all([
      git.status(path),
      git.branches(path),
      git.log(path, 30),
    ]);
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

  async function chooseRepo() {
    const picked = await open({ directory: true, multiple: false, title: "Repository öffnen" });
    if (typeof picked !== "string") return;
    await run(async () => {
      await git.open(picked);
      repoPath = picked;
      localStorage.setItem(STORAGE_KEY, picked);
      selected = null;
      await refresh();
    });
  }

  function select(path: string, isStaged: boolean) {
    selected = { path, staged: isStaged };
    run(loadDiff);
  }

  const stage = (files: string[]) => run(async () => { await git.stage(repoPath!, files); await refresh(); });
  const unstage = (files: string[]) => run(async () => { await git.unstage(repoPath!, files); await refresh(); });

  function commit() {
    run(async () => {
      const id = await git.commit(repoPath!, message);
      message = "";
      await refresh();
      notice = `Commit ${id.slice(0, 7)} erstellt.`;
    });
  }

  function switchTo(event: Event) {
    const name = (event.target as HTMLSelectElement).value;
    run(async () => { await git.switchBranch(repoPath!, name); await refresh(); }, `Gewechselt zu ${name}.`);
  }

  function createBranch() {
    const name = newBranch.trim();
    run(async () => {
      await git.createBranch(repoPath!, name, true);
      newBranch = "";
      await refresh();
    }, `Branch ${name} angelegt.`);
  }

  function lineClass(line: string): string {
    if (line.startsWith("@@")) return "hunk";
    if (line.startsWith("+") && !line.startsWith("+++")) return "add";
    if (line.startsWith("-") && !line.startsWith("---")) return "del";
    return "";
  }

  if (initialRepo) run(refresh);
</script>

<header>
  <h1>Git</h1>
  <button class="secondary" onclick={chooseRepo} disabled={busy}>Repository öffnen …</button>
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if !info}
  <section class="card empty">
    <p><strong>Noch kein Repository geöffnet</strong></p>
    <p class="muted">Wähle einen Ordner mit einem Git-Repository. Devwerft merkt sich die Auswahl.</p>
    <button class="primary" onclick={chooseRepo}>Repository öffnen …</button>
  </section>
{:else}
  <div class="toolbar">
    <select aria-label="Branch" onchange={switchTo} disabled={busy || branches.length === 0}>
      {#each branches as branch}
        <option value={branch.name} selected={branch.is_head}>
          {branch.name}{branch.ahead || branch.behind ? ` (↑${branch.ahead} ↓${branch.behind})` : ""}
        </option>
      {:else}
        <option>{info.head_branch ?? "kein Branch"}</option>
      {/each}
    </select>
    <input type="text" placeholder="neuer-branch" bind:value={newBranch} aria-label="Neuer Branch" />
    <button class="secondary" onclick={createBranch} disabled={busy || !newBranch.trim()}>Anlegen</button>
    <button class="secondary" onclick={() => run(refresh)} disabled={busy}>Aktualisieren</button>
    <span class="path" title={info.root}>{info.root}</span>
  </div>

  <div class="split">
    <section class="card">
      <div class="group-title">
        <span>Bereitgestellt ({staged.length})</span>
        {#if staged.length}<button onclick={() => unstage(staged.map((c) => c.path))}>alle zurücknehmen</button>{/if}
      </div>
      <ul class="files">
        {#each staged as change (change.path)}
          <li class:selected={selected?.path === change.path && selected.staged}>
            <button class="icon-btn" title="Zurücknehmen" onclick={() => unstage([change.path])}>−</button>
            <button class="file-btn" onclick={() => select(change.path, true)}>
              <span class="name">{change.path}</span>
              <span class="kind">{kindLabel[change.staged!]}</span>
            </button>
          </li>
        {:else}
          <li class="muted">Nichts bereitgestellt</li>
        {/each}
      </ul>

      <div class="group-title">
        <span>Änderungen ({unstaged.length})</span>
        {#if unstaged.length}<button onclick={() => stage(unstaged.map((c) => c.path))}>alle bereitstellen</button>{/if}
      </div>
      <ul class="files">
        {#each unstaged as change (change.path)}
          <li class:selected={selected?.path === change.path && !selected.staged}>
            <button class="icon-btn" title="Bereitstellen" onclick={() => stage([change.path])}>+</button>
            <button class="file-btn" onclick={() => select(change.path, false)}>
              <span class="name">{change.path}</span>
              <span class="kind">{kindLabel[change.unstaged!]}</span>
            </button>
          </li>
        {:else}
          <li class="muted">Arbeitsverzeichnis sauber</li>
        {/each}
      </ul>

      <div class="group-title"><span>Commit</span></div>
      <textarea placeholder="feat: kurze Beschreibung" bind:value={message} aria-label="Commit-Nachricht"></textarea>
      <p style="margin: 8px 0 0">
        <button class="primary" onclick={commit} disabled={busy || !staged.length || !message.trim()}>
          Commit auf {info.head_branch ?? "HEAD"}
        </button>
      </p>
    </section>

    <section class="card" style="padding: 0; overflow: hidden">
      {#if selected}
        <div class="group-title" style="margin: 0; padding: 12px 14px; border-bottom: 1px solid #e4e4e7">
          <span>{selected.path} · {selected.staged ? "bereitgestellt" : "Arbeitsverzeichnis"}</span>
        </div>
        <pre class="diff">{#each diffLines as line}<span class={lineClass(line)}>{line || " "}</span>{/each}</pre>
      {:else}
        <p class="muted empty">Wähle links eine Datei, um die Änderungen zu sehen.</p>
      {/if}
    </section>
  </div>

  <h2>Verlauf</h2>
  <section class="card" style="padding: 0">
    <ul class="log">
      {#each history as entry (entry.id)}
        <li>
          <span class="sha">{entry.id.slice(0, 7)}</span>
          <span class="summary">{entry.summary}</span>
          <span class="meta">{entry.author} · {relativeTime(entry.time)}</span>
        </li>
      {:else}
        <li class="muted">Noch keine Commits</li>
      {/each}
    </ul>
  </section>
{/if}
