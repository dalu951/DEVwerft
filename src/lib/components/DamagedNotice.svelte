<script lang="ts">
  import { tick } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { areaOf, damagedApi, type Damaged } from "#lib/damaged";
  import { t } from "#lib/i18n/index.svelte";

  // Ein Bereich liest seine Datei oft erst, wenn man ihn öffnet, deshalb wiederholt.
  const INTERVAL_MS = 15_000;

  let items = $state<Damaged[]>([]);
  let error = $state<string | null>(null);
  let busy = $state(false);

  async function load() {
    const list = await damagedApi.list().catch(() => null);
    if (!list) return;
    const grown = list.length > items.length;
    items = list;
    if (!grown) return;
    // Der Hinweis schiebt alles darunter weg. Wo die Tastatur steht, bleibt trotzdem zu sehen.
    await tick();
    const spot = document.activeElement;
    if (spot && spot !== document.body) spot.scrollIntoView({ block: "nearest" });
  }

  $effect(() => {
    load();
    const timer = setInterval(load, INTERVAL_MS);
    return () => clearInterval(timer);
  });

  async function confirm() {
    busy = true;
    error = null;
    try {
      await damagedApi.confirm(items.map((i) => i.copy));
      await load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

{#if items.length}
  <section class="notice warn" role="alert" aria-labelledby="damaged-title">
    <h2 id="damaged-title">{t("damaged.title")}</h2>
    <p>{t("damaged.text")}</p>
    <ul>
      {#each items as item (item.copy)}<li><Pointed text={areaOf(item.name)} /></li>{/each}
    </ul>
    {#if items.some((i) => i.halts)}<p><strong>{t("damaged.halts")}</strong></p>{/if}
    <p>{t("damaged.restore")}</p>
    <details>
      <summary>{t("damaged.where")}</summary>
      {#each items as item (item.copy)}<code>{item.copy}</code>{/each}
    </details>
    {#if error}<p role="alert"><Pointed text={error} /></p>{/if}
    <button class="ui-btn" onclick={confirm} disabled={busy}>{t("damaged.confirm")}</button>
  </section>
{/if}

<style>
  h2 { font-size: 15px; margin: 0 0 6px; }
  p, ul { margin: 0 0 8px; line-height: 1.5; }
  ul { padding-left: 20px; }
  details { margin-bottom: 10px; }
  summary { cursor: pointer; }
  code { display: block; overflow-wrap: anywhere; font-size: 12px; margin-top: 4px; }
</style>
