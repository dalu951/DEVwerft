<script lang="ts">
  import { fileName, type Tab } from "#lib/files.svelte";
  import { t } from "#lib/i18n/index.svelte";

  // Tableiste für alle geöffneten Dateien eines Projekts.
  let {
    tabs,
    active,
    onSelect,
    onClose,
  }: {
    tabs: Tab[];
    active: string | null;
    onSelect: (path: string) => void;
    onClose: (path: string) => void;
  } = $props();
</script>

{#if tabs.length}
  <div class="tabs" role="tablist" aria-label={t("files.openFiles")}>
    {#each tabs as tab (tab.path)}
      <div class={["tab", { active: tab.path === active, gone: tab.gone }]} title={tab.path}>
        <button class="tab-name" role="tab" aria-selected={tab.path === active} onclick={() => onSelect(tab.path)}>
          {fileName(tab.path)}
        </button>
        <button
          class={["tab-close", { dirty: tab.dirty }]}
          title={tab.dirty ? t("files.closeUnsaved") : t("files.close")}
          aria-label={t("files.closeItem", { name: fileName(tab.path) })}
          onclick={() => onClose(tab.path)}
        >
          <span class="x">×</span><span class="d"></span>
        </button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .tabs { display: flex; overflow-x: auto; border-bottom: 1px solid var(--border); background: var(--bg); flex: none; }
  .tab { display: flex; align-items: center; border-right: 1px solid var(--border); padding-right: 4px; }
  .tab.active { background: var(--surface); box-shadow: inset 0 -2px 0 var(--primary-bg); }
  .tab.gone .tab-name { text-decoration: line-through; color: var(--text-subtle); }
  .tab-name { all: unset; cursor: pointer; padding: 9px 4px 9px 14px; font-size: 13px; white-space: nowrap; color: var(--text-soft); }
  .tab.active .tab-name { color: inherit; font-weight: 500; }
  .tab-close { all: unset; cursor: pointer; width: 20px; height: 20px; border-radius: 5px; display: grid; place-items: center; color: var(--text-subtle); }
  .tab-close:hover { background: var(--surface-hover); color: inherit; }
  .tab-close .d { display: none; width: 8px; height: 8px; border-radius: 50%; background: var(--text-soft); }
  .tab-close.dirty .x { display: none; }
  .tab-close.dirty .d { display: block; }
  .tab-close.dirty:hover .x { display: block; }
  .tab-close.dirty:hover .d { display: none; }
</style>
