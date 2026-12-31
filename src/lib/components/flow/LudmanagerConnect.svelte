<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { invoke } from "#lib/tauri";
  import { t } from "#lib/i18n/index.svelte";
  import { ludmanagerBadge, type LudmanagerInfo } from "#lib/research";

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

<div class="lm" aria-label={t("ludmanager.aria")}>
  <div class="row-lm">
    <div class="text">
      <strong>{t("ludmanager.title")}</strong>
      <span class="ui-muted">
        {#if active}
          {t("ludmanager.active")}
        {:else if info?.status.state === "locked"}
          {t("ludmanager.locked")}
        {:else}
          {info?.message ?? t("ludmanager.checking")}
        {/if}
      </span>
    </div>
    <span class="ui-badge {badge.tone}">{badge.text}</span>
    {#if active}
      <button class="ui-btn small" onclick={disconnect} disabled={busy}>{t("ludmanager.disconnect")}</button>
    {:else if !open}
      <button class="ui-btn small" onclick={() => (open = true)}>{t("ludmanager.connect")}</button>
    {/if}
  </div>
  {#if open && !active}
    <form class="key" onsubmit={(e) => { e.preventDefault(); connect(); }}>
      <input
        class="ui-input"
        type="password"
        autocomplete="off"
        placeholder="lm_live_…"
        aria-label={t("ludmanager.keyLabel")}
        bind:value={key}
      />
      <button class="ui-btn primary small" type="submit" disabled={busy || !key.trim()}>
        {busy ? t("ludmanager.saving") : t("ludmanager.save")}
      </button>
      <button class="ui-btn small" type="button" onclick={() => { open = false; error = null; }}>{t("ludmanager.cancel")}</button>
    </form>
    <p class="ui-muted hint">
      {t("ludmanager.hint")}
    </p>
  {/if}
  {#if error}<p class="err" role="alert"><Pointed text={error} /></p>{/if}
</div>

<style>
  .lm { display: flex; flex-direction: column; gap: 8px; padding: 12px 14px; border: 1px solid #e4e4e7; border-radius: 10px; }
  .row-lm { display: flex; align-items: center; gap: 10px; }
  .text { display: flex; flex-direction: column; gap: 2px; flex: 1; min-width: 0; font-size: 13px; }
  .text .ui-muted { font-size: 12px; }
  .key { display: flex; gap: 8px; }
  .key input { flex: 1; }
  .hint { font-size: 12px; margin: 0; }
  .err { color: var(--err-fg); font-size: 12px; margin: 0; }
  .ui-btn.small { padding: 2px 8px; font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .lm { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .lm { border-color: #27272a; }
</style>
