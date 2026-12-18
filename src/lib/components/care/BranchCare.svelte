<script lang="ts">
  import { relativeTime } from "$lib/git";
  import { care, reasonLabel, type BranchCleanup, type DeletedBranch } from "$lib/care";

  let { repo }: { repo: string } = $props();

  let base = $state("");
  let staleDays = $state(90);
  let candidates = $state<BranchCleanup[]>([]);
  let chosen = $state<Set<string>>(new Set());
  let lastDeleted = $state<DeletedBranch[]>([]);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const unmergedChosen = $derived(candidates.filter((c) => chosen.has(c.name) && c.unique_commits > 0));

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function load() {
    const report = await care.branches(repo, base || null, staleDays);
    base = report.base;
    candidates = report.candidates;
    // Sicher löschbar sind nur Branches ohne eigene Commits; der Rest wird bewusst angehakt.
    chosen = new Set(report.candidates.filter((c) => c.unique_commits === 0).map((c) => c.name));
    loaded = true;
  }

  function toggle(name: string) {
    const next = new Set(chosen);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    chosen = next;
  }

  function remove() {
    run(async () => {
      const names = [...chosen];
      lastDeleted = await care.deleteBranches(repo, names, base, unmergedChosen.length > 0);
      notice = `${lastDeleted.length} ${lastDeleted.length === 1 ? "Branch" : "Branches"} gelöscht.`;
      await load();
    });
  }

  function undo() {
    run(async () => {
      await care.restoreBranches(repo, lastDeleted);
      notice = `${lastDeleted.length} wiederhergestellt.`;
      lastDeleted = [];
      await load();
    });
  }

  run(load);
</script>

<div class="toolbar">
  <label class="inline"><span>Basis</span> <input type="text" bind:value={base} size="12" aria-label="Basis-Branch" /></label>
  <label class="inline"><span>liegt still ab</span>
    <input type="number" min="7" max="3650" bind:value={staleDays} aria-label="Tage ohne Commit" class="ui-input days" /> <span>Tagen</span>
  </label>
  <button class="secondary" onclick={() => run(load)} disabled={busy}>Neu prüfen</button>
</div>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}
  <div class="notice ok" role="status">
    {notice}
    {#if lastDeleted.length}<button class="link" onclick={undo} disabled={busy}>Rückgängig</button>{/if}
  </div>
{/if}

{#if loaded && candidates.length === 0}
  <section class="card empty">
    <p><strong>Alles aufgeräumt</strong></p>
    <p class="muted">Keine zusammengeführten oder liegen gebliebenen Branches neben {base}.</p>
  </section>
{:else if loaded}
  <table>
    <thead>
      <tr><th style="width: 32px"></th><th>Branch</th><th>Grund</th><th>Letzter Commit</th></tr>
    </thead>
    <tbody>
      {#each candidates as c (c.name)}
        <tr>
          <td><input type="checkbox" checked={chosen.has(c.name)} onchange={() => toggle(c.name)} aria-label={`${c.name} auswählen`} /></td>
          <td>
            <div class="mono">{c.name}</div>
            {#if c.unique_commits > 0}
              <div class="hint">{c.unique_commits} {c.unique_commits === 1 ? "Commit fehlt" : "Commits fehlen"} in {base}</div>
            {/if}
          </td>
          <td><span class="ui-badge {c.reason === 'merged' ? 'ui-ok' : c.reason === 'gone' ? 'ui-neutral' : 'ui-warn'}">{reasonLabel[c.reason]}</span></td>
          <td><div class="summary">{c.summary}</div><div class="hint">{relativeTime(c.last_commit)}</div></td>
        </tr>
      {/each}
    </tbody>
  </table>

  <div class="actions">
    {#if unmergedChosen.length}
      <span class="warn-text">{unmergedChosen.length} ausgewählt mit Commits, die nicht in {base} sind. Du kannst sie danach wiederherstellen.</span>
    {/if}
    <button class="ui-btn {unmergedChosen.length ? 'danger' : 'primary'}" onclick={remove} disabled={busy || chosen.size === 0}>
      {chosen.size ? `${chosen.size} ${chosen.size === 1 ? "Branch" : "Branches"} löschen` : "Löschen"}
    </button>
  </div>
{/if}

<style>
  .inline { display: flex; align-items: center; gap: 6px; }
  .inline span { color: #71717a; }
  .days { width: 72px; padding: 6px 8px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .hint { color: #71717a; font-size: 12px; margin-top: 2px; }
  .summary { max-width: 360px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 16px; }
  .warn-text { color: #854d0e; font-size: 13px; }
  .link { all: unset; cursor: pointer; color: #2563eb; font-weight: 500; margin-left: 8px; }
  @media (prefers-color-scheme: dark) { .warn-text { color: #fde68a; } }
</style>
