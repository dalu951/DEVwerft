<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { git, relativeTime, type StashEntry } from "#lib/git";

  let {
    repo,
    stashes,
    busy,
    hasChanges,
    run,
  }: {
    repo: string;
    stashes: StashEntry[];
    busy: boolean;
    hasChanges: boolean;
    run: (action: () => Promise<string | void>) => void;
  } = $props();

  let message = $state("");
  let includeUntracked = $state(true);
  let confirming = $state<number | null>(null);

  function save() {
    const msg = message.trim();
    const untracked = includeUntracked;
    run(async () => {
      await git.stashSave(repo, msg || null, untracked);
      message = "";
      return t("stash.saved");
    });
  }

  function apply(entry: StashEntry) {
    run(async () => {
      await git.stashApply(repo, entry.index);
      return t("stash.applied", { name: entry.reference });
    });
  }

  function pop(entry: StashEntry) {
    run(async () => {
      await git.stashPop(repo, entry.index);
      return t("stash.popped", { name: entry.reference });
    });
  }

  function drop(entry: StashEntry) {
    if (confirming !== entry.index) {
      confirming = entry.index;
      return;
    }
    confirming = null;
    run(async () => {
      await git.stashDrop(repo, entry.index);
      return t("stash.dropped", { name: entry.reference });
    });
  }
</script>

<section class="card stash" aria-label={t("stash.title")}>
  <div class="save-row">
    <input
      type="text"
      bind:value={message}
      placeholder={t("stash.placeholder")}
      aria-label={t("stash.messageLabel")}
      disabled={busy}
    />
    <label class="untracked">
      <input type="checkbox" bind:checked={includeUntracked} disabled={busy} />
      <span>{t("stash.untracked")}</span>
    </label>
    <button class="secondary" onclick={save} disabled={busy || !hasChanges}>{t("stash.save")}</button>
  </div>

  {#if stashes.length}
    <ul class="entries">
      {#each stashes as entry (entry.reference)}
        <li>
          <div class="info">
            <div class="title">
              <span class="ref">{entry.reference}</span>
              {#if entry.branch}<span class="ui-badge ui-neutral">{entry.branch}</span>{/if}
              <strong>{entry.message}</strong>
            </div>
            <span class="muted small">{relativeTime(entry.time)}</span>
          </div>
          <div class="actions">
            <button class="secondary" onclick={() => apply(entry)} disabled={busy}>{t("stash.apply")}</button>
            <button class="secondary" onclick={() => pop(entry)} disabled={busy}>{t("stash.pop")}</button>
            {#if confirming === entry.index}
              <button class="secondary" onclick={() => (confirming = null)} disabled={busy}>{t("common.cancel")}</button>
              <button class="ui-btn danger" onclick={() => drop(entry)} disabled={busy}>{t("stash.confirmDrop")}</button>
            {:else}
              <button class="secondary" onclick={() => drop(entry)} disabled={busy}>{t("stash.drop")}</button>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="muted small empty-msg">{t("stash.empty")}</p>
  {/if}
</section>

<style>
  .stash { display: grid; gap: 12px; }
  .save-row { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .save-row input[type="text"] { flex: 1; min-width: 180px; }
  .untracked { display: flex; align-items: center; gap: 6px; font-size: 13px; cursor: pointer; }
  .entries { list-style: none; margin: 0; padding: 0; }
  .entries li { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 10px 0; border-top: 1px solid #f4f4f5; }
  .info { min-width: 0; flex: 1; display: grid; gap: 2px; }
  .title { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .ref { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--text-muted); }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .small { font-size: 12px; }
  .empty-msg { margin: 0; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .entries li { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .entries li { border-color: #27272a; }
</style>
