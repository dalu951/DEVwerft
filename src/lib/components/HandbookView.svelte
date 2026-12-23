<script lang="ts">
  import MarkdownPreview from "#lib/components/files/MarkdownPreview.svelte";
  import { chapters, searchChapters } from "#lib/handbook";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import "#lib/ui.css";

  let id = $state("");
  let query = $state("");
  let page = $state<HTMLElement | null>(null);

  const all = $derived(chapters(i18n.locale));
  const found = $derived(searchChapters(all, query));
  // Wer sucht, sieht sofort den ersten Treffer.
  const current = $derived(found.find((c) => c.id === id) ?? found[0]);
  const index = $derived(all.findIndex((c) => c.id === current?.id));

  function open(next: string) {
    query = "";
    id = next;
    page?.scrollIntoView({ block: "start" });
  }
</script>

<div class="handbook" bind:this={page}>
  <aside>
    <h1>{t("handbook.title")}</h1>
    <input class="ui-input" type="search" placeholder={t("handbook.search")} aria-label={t("handbook.search")} bind:value={query} />
    <ul aria-label={t("handbook.chapters")}>
      {#each found as chapter (chapter.id)}
        <li>
          <button class:active={chapter.id === current?.id} aria-current={chapter.id === current?.id ? "page" : undefined} onclick={() => (id = chapter.id)}>
            {chapter.title}
          </button>
        </li>
      {/each}
    </ul>
  </aside>

  <section class="ui-card">
    {#if current}
      <MarkdownPreview text={current.text} />
      <div class="turn">
        {#if index > 0}<button class="ui-btn" onclick={() => open(all[index - 1].id)}>{t("handbook.previous")}: {all[index - 1].title}</button>{/if}
        {#if index < all.length - 1}<button class="ui-btn next" onclick={() => open(all[index + 1].id)}>{t("handbook.next")}: {all[index + 1].title}</button>{/if}
      </div>
    {:else}
      <p class="ui-muted">{t("handbook.none")}</p>
    {/if}
  </section>
</div>

<style>
  .handbook { display: grid; grid-template-columns: 230px minmax(0, 1fr); gap: 24px; align-items: start; }
  aside { position: sticky; top: 24px; }
  aside .ui-input { width: 100%; }
  ul { list-style: none; margin: 12px 0 0; padding: 0; display: grid; gap: 2px; }
  ul button { all: unset; box-sizing: border-box; width: 100%; padding: 7px 10px; border-radius: 8px; cursor: pointer; line-height: 1.35; color: var(--text-soft); }
  ul button:hover { background: var(--surface-hover); }
  ul button:focus-visible { outline: 2px solid var(--accent); }
  ul button.active { background: var(--accent-soft); color: var(--accent); font-weight: 500; }
  section { max-width: 760px; }
  .turn { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 8px; padding: 8px 24px; }
  .turn .ui-btn { white-space: normal; text-align: left; }
  .next { margin-left: auto; }
  @media (max-width: 1000px) {
    .handbook { grid-template-columns: 1fr; }
    aside { position: static; }
  }
</style>
