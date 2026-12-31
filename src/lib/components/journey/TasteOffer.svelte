<script lang="ts">
  // „Soll ich mir das merken?“ (ADR-0146). Ohne Ja wird nichts gemerkt.
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { productNames, tasteApi, topicText, type Liking, type Suggestion } from "#lib/taste";

  let {
    project,
    fresh = 0,
    onKept = () => {},
  }: {
    /** Fragt nur nach dem, was auch in diesem Produkt vorkam. */
    project: string | null;
    /** Ändert sich der Wert, sieht die Karte neu nach. */
    fresh?: unknown;
    onKept?: (likings: Liking[]) => void;
  } = $props();

  let suggestion = $state<Suggestion | null>(null);
  let kept = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let requested = 0;

  $effect(() => {
    void fresh;
    const mine = ++requested;
    tasteApi
      .get(project)
      .then((taste) => mine === requested && (suggestion = taste.suggestion))
      .catch(() => {});
  });

  async function answer(work: (topic: string) => Promise<Liking[]>, yes: boolean) {
    if (!suggestion) return;
    busy = true;
    error = null;
    try {
      const likings = await work(suggestion.topic);
      requested++;
      suggestion = null;
      kept = yes;
      if (yes) onKept(likings);
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

{#if suggestion}
  <section class="ui-card" aria-labelledby="h-taste-offer">
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    <h2 id="h-taste-offer">{t("taste.offer.title")}</h2>
    <p>{t("taste.offer.text", { products: productNames(suggestion.products), text: topicText(suggestion.topic) })}</p>
    <div class="buttons">
      <button type="button" class="ui-btn primary" disabled={busy} onclick={() => answer((topic) => tasteApi.add(topicText(topic)), true)}>{t("taste.offer.yes")}</button>
      <button type="button" class="ui-btn" disabled={busy} onclick={() => answer(tasteApi.decline, false)}>{t("taste.offer.no")}</button>
    </div>
  </section>
{:else if kept}
  <p class="notice ui-ok" role="status"><Pointed text={t("taste.offer.kept")} /></p>
{/if}

<style>
  h2 { font-size: 15px; margin: 0; }
  p { line-height: 1.6; margin: 8px 0 14px; }
  .notice { margin: 0; }
  .notice.error { margin-bottom: 14px; }
  .buttons { display: flex; flex-wrap: wrap; gap: 10px; }
</style>
