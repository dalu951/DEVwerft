<script lang="ts">
  import {
    autoCheckEnabled,
    germanDate,
    percent,
    setAutoCheck,
    skippedVersion,
    skipVersion,
    updatesApi,
    type UpdateCheck,
    type UpdateProgress,
  } from "$lib/updates";

  // Erste Suche kurz nach dem Start, danach alle sechs Stunden.
  const FIRST_CHECK_MS = 5_000;
  const INTERVAL_MS = 6 * 60 * 60 * 1000;

  let check = $state<UpdateCheck | null>(null);
  let dismissed = $state(false);
  let searching = $state(false);
  let installing = $state(false);
  let progress = $state<UpdateProgress | null>(null);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);
  let auto = $state(true);

  const update = $derived(check?.available ?? null);
  const visible = $derived(update !== null && !dismissed);

  async function search(manual: boolean) {
    searching = true;
    error = null;
    message = null;
    try {
      const result = await updatesApi.check();
      check = result;
      if (result.available) {
        dismissed = !manual && skippedVersion() === result.available.version;
      } else if (manual) {
        message = result.configured ? `DEVwerft ${result.current} ist aktuell.` : null;
      }
    } catch (err) {
      // Automatische Suchen bleiben still, etwa ohne Netz.
      if (manual) error = String(err);
    } finally {
      searching = false;
    }
  }

  $effect(() => {
    auto = autoCheckEnabled();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const loop = async () => {
      if (autoCheckEnabled()) await search(false);
      timer = setTimeout(loop, INTERVAL_MS);
    };
    timer = setTimeout(loop, FIRST_CHECK_MS);
    return () => clearTimeout(timer);
  });

  function later() {
    if (update) skipVersion(update.version);
    dismissed = true;
  }

  function toggleAuto(event: Event) {
    auto = (event.currentTarget as HTMLInputElement).checked;
    setAutoCheck(auto);
  }

  async function install() {
    installing = true;
    error = null;
    const poll = setInterval(async () => {
      try {
        progress = await updatesApi.progress();
      } catch {
        // Fortschritt ist nur Anzeige.
      }
    }, 300);
    try {
      // Bei Erfolg startet DEVwerft neu und kommt hier nicht mehr an.
      await updatesApi.install();
    } catch (err) {
      error = String(err);
      installing = false;
    } finally {
      clearInterval(poll);
    }
  }
</script>

<div class="updates">
  {#if visible && update}
    <div class="ui-card update" role="status" aria-live="polite">
      <strong>Update auf {update.version}</strong>
      <span class="ui-muted small">Du hast {check?.current}.{#if update.date}{" "}Erschienen am {germanDate(update.date)}.{/if}</span>
      {#if update.notes}
        <details>
          <summary>Was ist neu?</summary>
          <p class="notes">{update.notes}</p>
        </details>
      {/if}
      {#if installing}
        {@const p = progress ? percent(progress) : null}
        <span class="small">{progress?.installing ? "Wird installiert, DEVwerft startet gleich neu …" : p !== null ? `Wird geladen … ${p} %` : "Wird geladen …"}</span>
        <progress max="100" value={progress?.installing ? 100 : (p ?? undefined)}></progress>
      {:else}
        <div class="actions">
          <button class="ui-btn primary" onclick={install}>Installieren</button>
          <button class="ui-btn" onclick={later}>Später</button>
        </div>
      {/if}
    </div>
  {/if}
  {#if error}<p class="small err" role="alert">{error}</p>{/if}
  {#if message}<p class="small ui-muted">{message}</p>{/if}
  {#if check?.configured !== false}
    <div class="footer small ui-muted">
      {#if check}<span>Version {check.current}</span>{/if}
      <button class="link" onclick={() => search(true)} disabled={searching || installing}>
        {searching ? "Sucht …" : "Nach Updates suchen"}
      </button>
      <label><input type="checkbox" checked={auto} onchange={toggleAuto} /> automatisch</label>
    </div>
  {/if}
</div>

<style>
  .updates { margin-top: auto; padding: 12px 4px 4px; display: flex; flex-direction: column; gap: 8px; }
  .update { padding: 12px; display: flex; flex-direction: column; gap: 6px; }
  .small { font-size: 12px; margin: 0; }
  .notes { white-space: pre-wrap; font-size: 12px; margin: 6px 0 0; max-height: 160px; overflow: auto; }
  summary { font-size: 12px; cursor: pointer; }
  .actions { display: flex; gap: 6px; }
  .actions .ui-btn { flex: 1 1 auto; min-width: 0; padding: 6px 8px; font-size: 13px; text-align: center; }
  progress { width: 100%; }
  .err { color: #b91c1c; }
  .footer { display: flex; flex-wrap: wrap; gap: 4px 10px; align-items: center; }
  .footer label { display: inline-flex; gap: 4px; align-items: center; }
  .link { all: unset; cursor: pointer; text-decoration: underline; }
  .link:disabled { cursor: default; opacity: 0.6; }
</style>
