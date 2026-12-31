<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { untrack } from "svelte";
  import CommitDetail from "#lib/components/git/CommitDetail.svelte";
  import { diffLineClass, git, kindLabel, relativeTime, type CommitDetail as Detail } from "#lib/git";
  import { t } from "#lib/i18n/index.svelte";
  import { insight, type FileCommit } from "#lib/insight";

  // Alle Commits einer Datei, auch unter früheren Namen (ADR-0080).
  let {
    root,
    path,
    pick,
    onClose,
  }: {
    root: string;
    path: string;
    /** Commit, der gleich aufgehen soll; `seq` macht gleiche Wünsche unterscheidbar. */
    pick: { commit: string; seq: number } | null;
    onClose: () => void;
  } = $props();

  const STEP = 100;
  let limit = $state(STEP);
  let commits = $state<FileCommit[]>([]);
  let more = $state(false);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let selected = $state<FileCommit | null>(null);
  let diff = $state("");
  let whole = $state<Detail | null>(null);
  let repoRoot = $state("");
  let round = 0;
  /** Zuletzt erfüllter Wunsch, damit er bei der nächsten Datei nicht wiederkommt. */
  let picked = 0;

  const lines = $derived(diff ? diff.split("\n") : []);

  async function attempt(work: (current: () => boolean) => Promise<void>) {
    const mine = ++round;
    loading = true;
    error = null;
    try {
      await work(() => mine === round);
    } catch (err) {
      if (mine === round) error = String(err);
    }
    if (mine === round) loading = false;
  }

  function reload() {
    return attempt(async (current) => {
      const [history, info] = await Promise.all([insight.fileHistory(root, path, limit), git.open(root)]);
      if (!current()) return;
      ({ commits, more } = history);
      repoRoot = info.root;
    });
  }

  function select(commit: FileCommit) {
    return attempt(async (current) => {
      const text = await insight.fileDiff(root, commit);
      if (!current()) return;
      whole = null;
      selected = commit;
      diff = text;
    });
  }

  function showWhole(id: string) {
    return attempt(async (current) => {
      const detail = await git.commitDetail(root, id);
      if (current()) whole = detail;
    });
  }

  function back() {
    selected = null;
    whole = null;
  }

  $effect(() => {
    void path;
    untrack(back);
  });

  $effect(() => {
    void path;
    void limit;
    const wish = pick;
    untrack(async () => {
      await reload();
      if (!wish || wish.seq === picked) return;
      picked = wish.seq;
      const known = commits.find((c) => c.id === wish.commit);
      await (known ? select(known) : showWhole(wish.commit));
    });
  });
</script>

<aside class="history" aria-label={t("insight.file")}>
  <div class="head">
    {#if selected || whole}
      <button class="secondary" onclick={back}>{t("insight.back")}</button>
    {:else}
      <strong>{t("insight.file")}</strong>
    {/if}
    <button class="close" title={t("insight.close")} aria-label={t("insight.close")} onclick={onClose}>×</button>
  </div>
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

  {#if whole}
    <CommitDetail repo={root} root={repoRoot} detail={whole} onClose={back} />
  {:else if selected}
    <div class="picked">
      <strong>{selected.summary}</strong>
      <span class="muted">{selected.id.slice(0, 7)} · {selected.author} · {relativeTime(selected.time)}</span>
      {#if selected.renamed_from}<span class="muted">{t("insight.renamed", { name: selected.renamed_from })}</span>{/if}
      <button class="secondary" onclick={() => selected && showWhole(selected.id)}>{t("insight.whole")}</button>
    </div>
    {#if lines.length}
      <pre class="diff">{#each lines as line, i (i)}<span class={diffLineClass(line)}>{line || " "}</span>{/each}</pre>
    {:else}
      <p class="muted pad">{t("insight.noDiff")}</p>
    {/if}
  {:else}
    <ul>
      {#each commits as commit (commit.id)}
        <li>
          <button class="entry" onclick={() => select(commit)}>
            <span class="summary">{commit.summary}</span>
            <span class="muted">{commit.author} · {relativeTime(commit.time)}{commit.kind === "modified" ? "" : ` · ${kindLabel[commit.kind]}`}</span>
            {#if commit.renamed_from}<span class="muted">{t("insight.renamed", { name: commit.renamed_from })}</span>{/if}
          </button>
        </li>
      {:else}
        <li class="muted pad">{loading ? t("insight.loading") : t("insight.fileEmpty")}</li>
      {/each}
    </ul>
    {#if more}<p class="pad"><button class="secondary" disabled={loading} onclick={() => (limit += STEP)}>{t("insight.more")}</button></p>{/if}
  {/if}
</aside>

<style>
  .history { width: 400px; flex: none; display: flex; flex-direction: column; min-height: 0; overflow: auto; border-left: 1px solid var(--border); background: var(--surface); font-size: 13px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--border); }
  .close { all: unset; cursor: pointer; padding: 2px 8px; border-radius: 6px; font-size: 16px; color: var(--text-muted); }
  .close:hover { background: var(--surface-hover); }
  .close:focus-visible, .entry:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { border-bottom: 1px solid var(--border-subtle); }
  .entry { all: unset; box-sizing: border-box; width: 100%; cursor: pointer; display: flex; flex-direction: column; gap: 2px; padding: 8px 12px; }
  .entry:hover { background: var(--surface-hover); }
  .summary { overflow-wrap: anywhere; }
  .muted { font-size: 12px; overflow-wrap: anywhere; }
  .pad { padding: 10px 12px; margin: 0; }
  .picked { display: flex; flex-direction: column; align-items: flex-start; gap: 4px; padding: 10px 12px; border-bottom: 1px solid var(--border); }
  .history pre.diff { max-height: none; flex: 1; }
  .history :global(.detail) { margin: 0; border: 0; border-radius: 0; }
</style>
