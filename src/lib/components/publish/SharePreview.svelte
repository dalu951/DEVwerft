<script lang="ts">
  // Was andere sehen, wenn der Link verschickt wird, und ob er irgendwo ins Leere
  // führt (ADR-0158). Nichts davon hält das Veröffentlichen auf.
  import { t } from "#lib/i18n/index.svelte";
  import { gapsWish, openGaps, publishApi, smallGap, type Review } from "#lib/publish";

  let {
    path,
    review,
    address,
    netlify,
    folder,
    onWish,
    hidden = $bindable(),
  }: {
    path: string;
    review: Review;
    address: string;
    netlify: boolean;
    /** Geht als Ordner hinaus, die Adresse kennt DEVwerft nicht. */
    folder: boolean;
    onWish: (text: string) => Promise<boolean>;
    hidden: boolean;
  } = $props();

  const SHOWN = 5;

  let picture = $state<string | null>(null);
  let noted = $state(false);

  const { preview } = $derived(review);
  const gaps = $derived(openGaps(review, netlify && !folder));

  $effect(() => {
    const id = review.id;
    if (folder || preview.picture === "none" || preview.picture === "own") return;
    publishApi.picture(path, id).then(
      (data) => (picture = data),
      () => (picture = null),
    );
  });
</script>

{#snippet wish()}
  {#if noted}<p>{t("publish.review.noted")}</p>
  {:else}<button class="ui-btn" onclick={async () => (noted = await onWish(gapsWish(gaps)))}>{t("publish.review.legalAdd")}</button>{/if}
{/snippet}

<section aria-labelledby="share-title">
  <h3 id="share-title">{t("publish.share.title")}</h3>
  <div class="shared" class:wide={preview.picture === "page"}>
    {#if picture && !folder}<img src={picture} alt={t(preview.picture === "page" ? "publish.share.page" : "publish.share.icon")} />{/if}
    <div class="text">
      <strong>{preview.title}</strong>
      {#if preview.description}<span>{preview.description}</span>{/if}
      {#if !folder}<span class="ui-muted small">{address}</span>{/if}
    </div>
  </div>
  {#if preview.picture === "own"}<p class="ui-muted small">{t("publish.share.own")}</p>
  {:else if folder}<p class="ui-muted small">{t("publish.share.folder")}</p>
  {:else if preview.picture === "page"}<p class="ui-muted small">{t("publish.share.empty")}</p>{/if}

  {#if gaps.links.length}
    <div class="notice">
      <p>{t("publish.gaps.links", { count: gaps.links.length })}</p>
      <ul>
        {#each gaps.links.slice(0, SHOWN) as link (`${link.page} ${link.target}`)}<li>{t("publish.gaps.link", { target: link.target, page: link.page })}</li>{/each}
        {#if gaps.links.length > SHOWN}<li>{t("publish.review.more", { count: gaps.links.length - SHOWN })}</li>{/if}
      </ul>
      {@render wish()}
    </div>
  {/if}
  {#if gaps.small.length}
    <div class="look">
      <p class="ui-muted small">{gaps.small.map(smallGap).join(" ")}</p>
      {#if !gaps.links.length}{@render wish()}{/if}
    </div>
  {/if}

  <label class="check"><input type="checkbox" bind:checked={hidden} /> {t("publish.hidden")}</label>
  <p class="ui-muted small">{t("publish.hidden.hint")}</p>
</section>

<style>
  section { display: flex; flex-direction: column; gap: 10px; margin-top: 14px; }
  h3 { font-size: 14px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  .shared { display: flex; max-width: 380px; overflow: hidden; border: 1px solid var(--border); border-radius: 10px; }
  .shared.wide { flex-direction: column; }
  img { width: 96px; height: 96px; object-fit: cover; }
  .wide img { width: 100%; height: auto; border-bottom: 1px solid var(--border); }
  .text { display: flex; flex-direction: column; gap: 2px; min-width: 0; padding: 10px 12px; line-height: 1.45; overflow-wrap: anywhere; }
  .small { font-size: 12px; }
  .notice { margin: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; line-height: 1.5; overflow-wrap: anywhere; background: var(--warn-bg); color: var(--warn-fg); }
  .notice ul { margin: 0; padding-left: 18px; }
  .look { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; }
  .check { display: flex; gap: 8px; align-items: center; font-weight: 500; }
</style>
