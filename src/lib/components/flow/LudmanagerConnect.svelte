<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { ludmanagerBadge, type LudmanagerInfo } from "$lib/research";

  // Wissen aus dem Ludmanager: standardmäßig angebunden, nutzbar nur mit Abo.
  let info = $state<LudmanagerInfo | null>(null);
  let open = $state(false);
  let key = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  const badge = $derived(ludmanagerBadge(info));
  const active = $derived(info?.status.state === "active");

  async function load() {
    try {
      info = await invoke<LudmanagerInfo>("ludmanager_status");
    } catch (err) {
      error = String(err);
    }
  }

  async function connect() {
    busy = true;
    error = null;
    try {
      info = await invoke<LudmanagerInfo>("ludmanager_connect", { key });
      if (info.status.state === "active") {
        open = false;
        key = "";
      }
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function disconnect() {
    busy = true;
    try {
      info = await invoke<LudmanagerInfo>("ludmanager_disconnect");
    } finally {
      busy = false;
    }
  }

  load();
</script>

<div class="lm" aria-label="Wissen aus dem Ludmanager">
  <div class="row-lm">
    <div class="text">
      <strong>Wissen aus dem Ludmanager</strong>
      <span class="ui-muted">
        {#if active}
          Notizen und Entscheidungen fließen in die Forschung ein.
        {:else if info?.status.state === "locked"}
          Im Ludmanager-Abo enthalten. Trage deinen Schlüssel ein, um es zu nutzen.
        {:else}
          {info?.message ?? "Verbindung wird geprüft …"}
        {/if}
      </span>
    </div>
    <span class="ui-badge {badge.tone}">{badge.text}</span>
    {#if active}
      <button class="ui-btn small" onclick={disconnect} disabled={busy}>Trennen</button>
    {:else if !open}
      <button class="ui-btn small" onclick={() => (open = true)}>Verbinden</button>
    {/if}
  </div>
  {#if open && !active}
    <form class="key" onsubmit={(e) => { e.preventDefault(); connect(); }}>
      <input
        class="ui-input"
        type="password"
        autocomplete="off"
        placeholder="lm_live_…"
        aria-label="Ludmanager-Schlüssel"
        bind:value={key}
      />
      <button class="ui-btn primary small" type="submit" disabled={busy || !key.trim()}>
        {busy ? "Prüft …" : "Prüfen und speichern"}
      </button>
      <button class="ui-btn small" type="button" onclick={() => { open = false; error = null; }}>Abbrechen</button>
    </form>
    <p class="ui-muted hint">
      Den Schlüssel findest du im Ludmanager unter Einstellungen. Er wird nur gespeichert, wenn dein Abo aktiv ist, und liegt im Schlüsselbund deines Rechners.
    </p>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
</div>

<style>
  .lm { display: flex; flex-direction: column; gap: 8px; padding: 12px 14px; border: 1px solid #e4e4e7; border-radius: 10px; }
  .row-lm { display: flex; align-items: center; gap: 10px; }
  .text { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; font-size: 13px; }
  .text .ui-muted { font-size: 12px; }
  .key { display: flex; gap: 8px; }
  .key input { flex: 1; }
  .hint { font-size: 12px; margin: 0; }
  .err { color: #b91c1c; font-size: 12px; margin: 0; }
  .ui-btn.small { padding: 2px 8px; font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    .lm { border-color: #27272a; }
  }
</style>
