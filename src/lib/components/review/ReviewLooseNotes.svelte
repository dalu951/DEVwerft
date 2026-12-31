<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import type { ReviewNote } from "#lib/hunks";

  let {
    notes,
    busy,
    onRemoveNote,
  }: {
    notes: ReviewNote[];
    busy: boolean;
    onRemoveNote: (id: string) => void;
  } = $props();
</script>

{#if notes.length}
  <h2>{t("hunks.moreNotes")}</h2>
  <section class="card plain">
    {#each notes as note (note.id)}
      <div class="note">
        <div>
          <span class="muted">{note.path}{note.line ? `, ${t("hunks.line", { line: note.line })}` : ""}</span>
          <p>{note.text}</p>
        </div>
        <button class="link" onclick={() => onRemoveNote(note.id)} disabled={busy}>{t("common.remove")}</button>
      </div>
    {/each}
  </section>
{/if}

<style>
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; font-size: 13px; }
  .link:disabled { opacity: .5; cursor: default; }
  .note { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; margin: 8px 0; padding: 10px 12px; border-radius: 8px; background: var(--warn-bg); border: 1px solid color-mix(in srgb, var(--warn-fg) 30%, var(--warn-bg)); }
  .note p { margin: 2px 0 0; white-space: pre-wrap; }
  .note .muted { font-size: 12px; }
</style>
