<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { projectApi, workspace, type ProjectSummaryItem } from "$lib/projects.svelte";

  let { open, onClose }: { open: boolean; onClose: () => void } = $props();

  let items = $state<ProjectSummaryItem[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let query = $state("");

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (p) => p.name.toLowerCase().includes(q) || p.path.toLowerCase().includes(q) || (p.branch ?? "").toLowerCase().includes(q),
    );
  });

  $effect(() => {
    if (!open) return;
    loading = true;
    error = null;
    projectApi
      .summary()
      .then((list) => (items = list))
      .catch((err) => (error = String(err)))
      .finally(() => (loading = false));
  });

  async function select(id: string) {
    try {
      await workspace.activate(id);
      onClose();
    } catch (err) {
      error = String(err);
    }
  }

  function onKey(event: KeyboardEvent) {
    if (open && event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={onClose}></div>
  <div class="modal" role="dialog" aria-modal="true" aria-label={t("cockpit.title")}>
    <header>
      <h2>{t("cockpit.title")}</h2>
      <button class="secondary" onclick={onClose}>{t("cockpit.close")}</button>
    </header>
    <input
      type="search"
      class="filter"
      bind:value={query}
      placeholder={t("cockpit.filter")}
      aria-label={t("cockpit.filter")}
    />
    {#if error}<div class="notice error" role="alert">{error}</div>{/if}
    {#if loading && !items.length}
      <p class="muted">{t("common.loading")}</p>
    {:else}
      <div class="grid">
        {#each filtered as p (p.id)}
          <article class="card item" class:active={p.id === workspace.activeId}>
            <div class="top">
              <div>
                <strong>{p.name}</strong>
                {#if p.missing}<span class="ui-badge ui-warn">{t("switcher.missing")}</span>{/if}
              </div>
              <button class="secondary" disabled={p.missing} onclick={() => select(p.id)}>{t("cockpit.open")}</button>
            </div>
            <p class="muted path">{p.path}</p>
            <div class="meta">
              {#if p.branch}<span class="ui-badge ui-neutral">{p.branch}</span>{/if}
              <span class="ui-badge {p.dirty > 0 ? 'ui-warn' : 'ui-ok'}">
                {p.dirty > 0 ? t("cockpit.dirty", { count: p.dirty }) : t("cockpit.clean")}
              </span>
              {#if p.running > 0}<span class="ui-badge ui-ok">{t("cockpit.running", { count: p.running })}</span>{/if}
              {#if p.hints_critical > 0}
                <span class="ui-badge ui-err">{t("cockpit.critical", { count: p.hints_critical })}</span>
              {:else if p.hints_total > 0}
                <span class="ui-badge ui-neutral">{t("cockpit.hints", { count: p.hints_total })}</span>
              {/if}
            </div>
            {#if p.roadmap_progress !== null}
              {@const pct = Math.round(p.roadmap_progress * 100)}
              <div class="progress-wrap">
                <div class="bar"><div class="fill" style="width: {Math.max(0, Math.min(100, pct))}%"></div></div>
                <span class="muted small">{t("cockpit.roadmap", { percent: pct })}</span>
              </div>
            {/if}
          </article>
        {:else}
          <p class="muted">{t("cockpit.empty")}</p>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(9, 9, 11, 0.45); z-index: 120; }
  .modal {
    position: fixed; top: 8vh; left: 50%; transform: translateX(-50%); z-index: 121;
    width: min(860px, calc(100vw - 32px)); max-height: 82vh; overflow-y: auto;
    background: #fff; border: 1px solid #e4e4e7; border-radius: 14px; padding: 20px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.22); display: grid; gap: 14px;
  }
  header { display: flex; justify-content: space-between; align-items: center; }
  h2 { margin: 0; font-size: 18px; }
  .filter { width: 100%; box-sizing: border-box; font: inherit; padding: 8px 12px; border: 1px solid #e4e4e7; border-radius: 8px; background: #fff; color: inherit; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 12px; }
  .item { display: grid; gap: 8px; padding: 14px; }
  .item.active { border-color: #18181b; }
  .top { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .top div { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .path { margin: 0; font-size: 11.5px; font-family: ui-monospace, monospace; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { display: flex; flex-wrap: wrap; gap: 6px; }
  .progress-wrap { display: grid; gap: 4px; }
  .bar { height: 6px; border-radius: 999px; background: #e4e4e7; overflow: hidden; }
  .fill { height: 100%; background: #16a34a; }
  .small { font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .modal, :global(:root:not([data-theme="light"])) .filter { background: #18181b; border-color: #27272a; color: #fafafa; }
    :global(:root:not([data-theme="light"])) .item.active { border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .bar { background: #27272a; }
  }
  :global(:root[data-theme="dark"]) .modal, :global(:root[data-theme="dark"]) .filter { background: #18181b; border-color: #27272a; color: #fafafa; }
  :global(:root[data-theme="dark"]) .item.active { border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .bar { background: #27272a; }
</style>
