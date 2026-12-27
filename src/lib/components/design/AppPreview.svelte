<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { terminalApi, type Script, type TerminalInfo } from "#lib/terminal";

  // Die laufende App des Nutzers aus dem eingebauten Terminal (ADR-0020).
  let { repo, reloadKey }: { repo: string; reloadKey: number } = $props();

  let terminals = $state<TerminalInfo[]>([]);
  let script = $state<Script | null>(null);
  let starting = $state(false);
  let manual = $state(0);
  let error = $state<string | null>(null);

  const running = $derived(terminals.find((item) => item.running && item.url) ?? null);
  const waiting = $derived(starting || terminals.some((item) => item.running && item.dev_server && !item.url));

  async function refresh() {
    try {
      terminals = await terminalApi.list(repo);
    } catch {
      terminals = [];
    }
  }

  $effect(() => {
    terminalApi
      .scripts(repo)
      .then((list) => (script = list.find((item) => item.dev_server) ?? null))
      .catch(() => (script = null));
    refresh();
    const timer = setInterval(refresh, 2_000);
    return () => clearInterval(timer);
  });

  async function start() {
    if (!script) return;
    starting = true;
    error = null;
    try {
      await terminalApi.open(repo, script.id, 100, 30, () => {});
      await refresh();
    } catch (err) {
      error = String(err);
    } finally {
      starting = false;
    }
  }
</script>

{#if error}<p class="ui-err note" role="alert"><Pointed text={error} /></p>{/if}
{#if running?.url}
  <div class="bar">
    <span class="ui-muted">{t("design.appSaved")}</span>
    <button class="ui-btn" onclick={() => manual++}>{t("design.appReload")}</button>
  </div>
  {#key `${running.url}-${reloadKey}-${manual}`}
    <iframe src={running.url} title={t("design.appFrame")}></iframe>
  {/key}
{:else}
  <div class="empty">
    <p class="ui-muted">{waiting ? t("design.appStarting") : t("design.appStopped")}</p>
    {#if script && !waiting}<button class="ui-btn primary" onclick={start}>{t("design.appStart")}</button>{/if}
  </div>
{/if}

<style>
  .bar { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 8px 12px; font-size: 12.5px; border-bottom: 1px solid var(--border); }
  iframe { display: block; width: 100%; height: 620px; border: 0; background: #fff; }
  .empty { padding: 80px 20px; text-align: center; }
  .note { margin: 0; padding: 10px 14px; }
</style>
