<script lang="ts">
  import { editorPrefs, fileName, type Tab } from "#lib/files.svelte";
  import { t } from "#lib/i18n/index.svelte";

  // Hinweiszeilen, Pfad-Aktionsleiste und einklappbare Editor-Einstellungen.
  let {
    activeTab,
    error,
    closing,
    activeIsMarkdown,
    mdMode,
    inGit,
    blameOn,
    historyOn,
    onDismissError,
    onSaveAndClose,
    onForceClose,
    onCancelClose,
    onReload,
    onKeepMine,
    onRecreate,
    onMdMode,
    onToggleBlame,
    onToggleHistory,
  }: {
    activeTab: Tab | null;
    error: string | null;
    closing: string | null;
    activeIsMarkdown: boolean;
    mdMode: "code" | "preview" | "split";
    inGit: boolean;
    blameOn: boolean;
    historyOn: boolean;
    onDismissError: () => void;
    onSaveAndClose: (path: string) => Promise<void>;
    onForceClose: (path: string) => void;
    onCancelClose: () => void;
    onReload: (path: string) => Promise<void>;
    onKeepMine: (path: string) => Promise<void>;
    onRecreate: (path: string) => Promise<void>;
    onMdMode: (mode: "code" | "preview" | "split") => void;
    onToggleBlame: () => void;
    onToggleHistory: () => void;
  } = $props();

  let showPrefs = $state(false);
</script>

{#if error}
  <div class="bar error" role="alert">
    <span>{error}</span>
    <button class="mini" onclick={onDismissError}>{t("files.close")}</button>
  </div>
{/if}

{#if activeTab}
  {#if closing === activeTab.path}
    <div class="bar warn" role="alert">
      <span>{t("files.unsavedChanges", { name: fileName(activeTab.path) })}</span>
      <button class="mini primary-mini" onclick={() => onSaveAndClose(activeTab.path)}>{t("files.saveAndClose")}</button>
      <button class="mini" onclick={() => onForceClose(activeTab.path)}>{t("files.discard")}</button>
      <button class="mini" onclick={onCancelClose}>{t("files.cancel")}</button>
    </div>
  {/if}
  {#if activeTab.conflict}
    <div class="bar warn" role="alert">
      <span>{t("files.changedOutside")}</span>
      <button class="mini" onclick={() => onReload(activeTab.path)}>{t("files.reload")}</button>
      <button class="mini" onclick={() => onKeepMine(activeTab.path)}>{t("files.keepMine")}</button>
    </div>
  {:else if activeTab.gone}
    <div class="bar warn" role="status">
      <span>{t("files.gone")}</span>
      {#if activeTab.state}<button class="mini" onclick={() => onRecreate(activeTab.path)}>{t("files.recreate")}</button>{/if}
      <button class="mini" onclick={() => onForceClose(activeTab.path)}>{t("files.closeTab")}</button>
    </div>
  {/if}

  <div class="crumbs-row">
    <div class="crumbs">{activeTab.path.split("/").join(" › ")}</div>
    <div class="crumbs-actions">
      {#if activeIsMarkdown}
        <button class={["mini", { "primary-mini": mdMode === "code" }]} onclick={() => onMdMode("code")}>{t("files.viewCode")}</button>
        <button class={["mini", { "primary-mini": mdMode === "split" }]} onclick={() => onMdMode("split")}>{t("files.viewSplit")}</button>
        <button class={["mini", { "primary-mini": mdMode === "preview" }]} onclick={() => onMdMode("preview")}>{t("files.viewPreview")}</button>
      {/if}
      {#if inGit && activeTab.state}
        <button class={["mini", { "primary-mini": blameOn }]} aria-pressed={blameOn} title={t("insight.blameHint")} onclick={onToggleBlame}>{t("insight.blame")}</button>
        <button class={["mini", { "primary-mini": historyOn }]} aria-pressed={historyOn} title={t("insight.fileHint")} onclick={onToggleHistory}>{t("insight.file")}</button>
      {/if}
      <button class="mini" onclick={() => (showPrefs = !showPrefs)}>{t("files.editorPrefs")}</button>
    </div>
  </div>

  {#if showPrefs}
    <div class="prefs-bar">
      <label>{t("files.fontSize")}
        <input type="number" min="12" max="18" value={editorPrefs.value.fontSize} oninput={(e) => editorPrefs.update({ fontSize: Number(e.currentTarget.value) })} />
      </label>
      <label class="prefs-check">
        <input type="checkbox" checked={editorPrefs.value.wordWrap} onchange={(e) => editorPrefs.update({ wordWrap: e.currentTarget.checked })} />
        {t("files.wordWrap")}
      </label>
      <label>{t("files.tabSize")}
        <select value={String(editorPrefs.value.tabSize)} onchange={(e) => editorPrefs.update({ tabSize: e.currentTarget.value === "4" ? 4 : 2 })}>
          <option value="2">2</option>
          <option value="4">4</option>
        </select>
      </label>
    </div>
  {/if}
{/if}

<style>
  .bar { display: flex; align-items: center; gap: 8px; padding: 8px 14px; font-size: 13px; flex: none; }
  .bar span { flex: 1; }
  .bar.warn { background: var(--warn-bg); color: var(--warn-fg); }
  .bar.error { background: var(--err-bg); color: var(--err-fg); }
  .crumbs-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 4px 14px; border-bottom: 1px solid var(--border-subtle); flex: none; }
  .crumbs { font-size: 12px; color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .crumbs-actions { display: flex; gap: 4px; flex: none; }
  .prefs-bar { display: flex; gap: 14px; align-items: center; flex-wrap: wrap; padding: 6px 14px; border-bottom: 1px solid var(--border-subtle); font-size: 12px; background: var(--bg); }
  .prefs-bar label { display: flex; align-items: center; gap: 6px; }
  .prefs-bar input[type="number"] { width: 54px; padding: 2px 4px; }
  .mini { all: unset; cursor: pointer; font-size: 12px; padding: 2px 7px; border-radius: 6px; border: 1px solid var(--border); background: var(--surface); white-space: nowrap; }
  .mini.primary-mini { background: var(--primary-bg); color: var(--primary-fg); border-color: var(--primary-bg); }
</style>
