<script lang="ts">
  // Was DEVwerft selbst installiert hat und wie aktuell es ist (ADR-0118).
  // Kommt alles vom Nutzer, bleibt die Karte unsichtbar.
  import Pointed from "#lib/components/Pointed.svelte";
  import { said, t } from "#lib/i18n/index.svelte";
  import { freshnessText, renewable, toolbox, type Held, type Renewal } from "#lib/toolbox";

  let { onChanged }: { onChanged?: () => void } = $props();

  const uid = $props.id();
  let items = $state<Held[]>([]);
  let renewal = $state<Renewal | null>(null);
  let error = $state<string | null>(null);

  const open = $derived(renewable(items));

  async function look() {
    try {
      items = await toolbox.held();
    } catch (err) {
      error = String(err);
    }
  }

  // Es läuft auch weiter, wenn man den Bereich verlässt.
  $effect(() => {
    let gone = false;
    let timer: ReturnType<typeof setTimeout>;
    async function follow() {
      const before = renewal?.running ?? false;
      const next = await toolbox.renewal().catch(() => renewal);
      if (gone) return;
      renewal = next;
      if (before && !next?.running) {
        await look();
        onChanged?.();
      }
      if (!gone) timer = setTimeout(follow, next?.running ? 1000 : 5000);
    }
    look().then(follow);
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });

  async function renew() {
    error = null;
    try {
      await toolbox.renew();
      renewal = await toolbox.renewal();
    } catch (err) {
      error = String(err);
    }
  }
</script>

{#if items.length > 0}
  <section class="ui-card" aria-labelledby="{uid}-title">
    <div class="head">
      <div>
        <h2 id="{uid}-title">{t("ownTools.title")}</h2>
        <p class="ui-muted small">{t("ownTools.hint")}</p>
      </div>
      {#if open && !renewal?.running}
        <button type="button" class="ui-btn" onclick={renew}>{t(open === "again" ? "ownTools.again" : "ownTools.renew")}</button>
      {/if}
    </div>
    <ul>
      {#each items as item, index (index)}
        <li>
          <span>{item.label} <span class="ui-muted small">{item.version ?? ""}</span></span>
          <span class="ui-badge {item.freshness === 'current' ? 'ui-ok' : 'ui-warn'}">{freshnessText(item)}</span>
        </li>
      {/each}
    </ul>
    {#if renewal?.running}
      <p class="small" role="status">{t("ownTools.running")}</p>
    {:else if renewal?.waiting && open}
      <p class="small" role="status"><Pointed text={t("ownTools.waiting")} /></p>
    {:else if error || renewal?.error}
      <p class="message ui-err" role="alert"><Pointed text={error ?? said(renewal?.error ?? "")} /></p>
    {/if}
  </section>
{/if}

<style>
  section { margin-top: 16px; padding: 14px 16px; display: grid; gap: 10px; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .head button { white-space: nowrap; }
  h2 { margin: 0; font-size: inherit; font-weight: 600; }
  p { margin: 0; line-height: 1.5; }
  .small { font-size: 12px; }
  .head .small { margin-top: 2px; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 6px 0; border-bottom: 1px solid var(--border); }
  li:last-child { border-bottom: 0; }
  .message { padding: 10px 14px; border-radius: 8px; }
</style>
