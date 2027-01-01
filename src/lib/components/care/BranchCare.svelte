<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { relativeTime } from "#lib/git";
  import { care, reasonLabel, type BranchCleanup, type DeletedBranch } from "#lib/care";

  let { repo }: { repo: string } = $props();

  let base = $state("");
  let staleDays = $state(90);
  let candidates = $state<BranchCleanup[]>([]);
  const chosen = new SvelteSet<string>();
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
    chosen.clear();
    for (const c of report.candidates) {
      if (c.unique_commits === 0) chosen.add(c.name);
    }
    loaded = true;
  }

  function toggle(name: string) {
    if (chosen.has(name)) chosen.delete(name);
    else chosen.add(name);
  }

  function remove() {
    run(async () => {
      const names = [...chosen];
      lastDeleted = await care.deleteBranches(repo, names, base, unmergedChosen.length > 0);
      notice = t("branches.deleted", { count: lastDeleted.length });
      await load();
    });
  }

  function undo() {
    run(async () => {
      await care.restoreBranches(repo, lastDeleted);
      notice = t("branches.restored", { n: lastDeleted.length });
      lastDeleted = [];
      await load();
    });
  }

  run(load);
</script>

<div class="toolbar">
  <label class="inline"><span>{t("branches.base")}</span> <input type="text" bind:value={base} size="12" aria-label={t("branches.baseLabel")} /></label>
  <label class="inline"><span>{t("branches.staleFrom")}</span>
    <input type="number" min="7" max="3650" bind:value={staleDays} aria-label={t("branches.daysLabel")} class="ui-input days" /> <span>{t("branches.days")}</span>
  </label>
  <button class="secondary" onclick={() => run(load)} disabled={busy}>{t("care.recheck")}</button>
</div>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}
  <div class="notice ok" role="status">
    {notice}
    {#if lastDeleted.length}<button class="link" onclick={undo} disabled={busy}>{t("care.undo")}</button>{/if}
  </div>
{/if}

{#if loaded && candidates.length === 0}
  <section class="card empty">
    <p><strong>{t("branches.allClean")}</strong></p>
    <p class="muted">{t("branches.allCleanText", { base })}</p>
  </section>
{:else if loaded}
  <table>
    <thead>
      <tr><th style="width: 32px"></th><th>{t("branches.colBranch")}</th><th>{t("branches.colReason")}</th><th>{t("branches.colLast")}</th></tr>
    </thead>
    <tbody>
      {#each candidates as c (c.name)}
        <tr>
          <td><input type="checkbox" checked={chosen.has(c.name)} onchange={() => toggle(c.name)} aria-label={t("branches.select", { name: c.name })} /></td>
          <td>
            <div class="mono">{c.name}</div>
            {#if c.unique_commits > 0}
              <div class="hint">{t("branches.missing", { count: c.unique_commits, base })}</div>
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
      <span class="warn-text">{t("branches.unmerged", { n: unmergedChosen.length, base })}</span>
    {/if}
    <button class="ui-btn {unmergedChosen.length ? 'danger' : 'primary'}" onclick={remove} disabled={busy || chosen.size === 0}>
      {chosen.size ? t("branches.deleteN", { count: chosen.size }) : t("branches.delete")}
    </button>
  </div>
{/if}

<style>
  .inline { display: flex; align-items: center; gap: 6px; }
  .inline span { color: var(--text-muted); }
  .days { width: 72px; padding: 6px 8px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .hint { color: var(--text-muted); font-size: 12px; margin-top: 2px; }
  .summary { max-width: 360px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 16px; }
  .warn-text { color: var(--warn-fg); font-size: 13px; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; margin-left: 8px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .warn-text { color: #fde68a; }
  }
  :global(:root[data-theme="dark"]) .warn-text { color: #fde68a; }
</style>
