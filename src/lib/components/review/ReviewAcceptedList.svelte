<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import type { ReviewFile, ReviewHunk } from "#lib/hunks";

  let {
    accepted,
    acceptedCount,
    busy,
    onUnaccept,
  }: {
    accepted: ReviewFile[];
    acceptedCount: number;
    busy: boolean;
    onUnaccept: (file: ReviewFile, hunk: ReviewHunk) => void;
  } = $props();

  let showAccepted = $state(false);

  const hunkLabel = (file: ReviewFile, hunk: ReviewHunk) =>
    file.whole_file ? file.path : `${file.path}${hunk.section ? ` · ${hunk.section}` : ""}`;
</script>

{#if acceptedCount}
  <h2>
    <button class="toggle" onclick={() => (showAccepted = !showAccepted)} aria-expanded={showAccepted}>
      {showAccepted ? "▾" : "▸"} {t("hunks.acceptedHeading", { count: acceptedCount })}
    </button>
  </h2>
  {#if showAccepted}
    <section class="card plain">
      <ul class="accepted">
        {#each accepted as file (file.path)}
          {#each file.hunks as hunk (hunk.id)}
            <li>
              <span class="path">{hunkLabel(file, hunk)}</span>
              <span class="stat"><span class="plus">+{hunk.added}</span> <span class="minus">−{hunk.removed}</span></span>
              <button class="link" onclick={() => onUnaccept(file, hunk)} disabled={busy}>{t("hunks.unaccept")}</button>
            </li>
          {/each}
        {/each}
      </ul>
    </section>
  {/if}
{/if}

<style>
  .toggle { all: unset; cursor: pointer; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; font-size: 13px; }
  .link:disabled { opacity: .5; cursor: default; }
  .path { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .stat { font-family: ui-monospace, monospace; font-size: 12px; margin-left: auto; }
  .plus { color: var(--ok-fg); }
  .minus { color: var(--err-fg); }
  ul.accepted { list-style: none; margin: 0; padding: 0; }
  ul.accepted li { display: flex; align-items: center; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--border-subtle); }
  ul.accepted li:last-child { border-bottom: 0; }
</style>
