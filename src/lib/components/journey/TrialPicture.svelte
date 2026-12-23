<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { trialApi } from "#lib/trial";

  // Lädt ein Bild erst, wenn es gezeigt wird. `at` sorgt nach einem neuen
  // Probelauf für das neue Bild, denn der Dateiname bleibt gleich.
  let {
    path,
    name,
    at,
    caption,
    alt,
    phone = false,
    onOpen,
  }: {
    path: string;
    name: string;
    at: number;
    caption: string;
    alt: string;
    phone?: boolean;
    onOpen: (src: string, alt: string) => void;
  } = $props();

  let src = $state<string | null>(null);
  let gone = $state(false);

  $effect(() => {
    void at;
    let current = true;
    gone = false;
    trialApi.picture(path, name).then(
      (data) => {
        if (current) src = data;
      },
      () => {
        if (current) gone = true;
      },
    );
    return () => {
      current = false;
    };
  });
</script>

<figure class:phone>
  {#if gone}
    <div class="frame ui-muted">{t("trial.picture.gone")}</div>
  {:else if src}
    <button class="frame" onclick={() => src && onOpen(src, alt)} aria-label={t("trial.picture.open", { name: alt })}>
      <img {src} {alt} />
    </button>
  {:else}
    <div class="frame"></div>
  {/if}
  <figcaption class="ui-muted">{caption}</figcaption>
</figure>

<style>
  figure { margin: 0; flex: 1 1 0; min-width: 0; display: flex; flex-direction: column; gap: 6px; }
  .phone { flex: 0 0 auto; width: 104px; }
  .frame { display: grid; place-items: center; width: 100%; aspect-ratio: 1280 / 800; padding: 0; border: 1px solid var(--border); border-radius: 8px; overflow: hidden; background: var(--neutral-bg); font-size: 12px; }
  .phone .frame { aspect-ratio: 390 / 844; }
  button.frame { cursor: zoom-in; }
  img { width: 100%; height: 100%; object-fit: contain; display: block; }
  figcaption { font-size: 12px; }
</style>
