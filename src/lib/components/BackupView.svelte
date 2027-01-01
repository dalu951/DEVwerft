<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { onDestroy } from "svelte";
  import { open as pick, save as pickTarget } from "@tauri-apps/plugin-dialog";
  import Dialog from "#lib/components/Dialog.svelte";
  import ProtectPanel from "#lib/components/backup/ProtectPanel.svelte";
  import SpacePanel from "#lib/components/backup/SpacePanel.svelte";
  import MirrorPanel from "#lib/components/backup/MirrorPanel.svelte";
  import {
    applyUi,
    backup,
    badge,
    collectUi,
    formatBytes,
    formatStand,
    health,
    orphans,
    parentOf,
    savedOf,
    type BackupOverview,
    type Interval,
    type SavedProject,
    type Stand,
  } from "#lib/backup";
  import { relativeTime } from "#lib/git";
  import { t, said } from "#lib/i18n/index.svelte";
  import { workspace } from "#lib/projects.svelte";

  let { onNavigate }: { onNavigate: (section: "Dienste") => void } = $props();

  let data = $state<BackupOverview | null>(null);
  let expanded = $state<string | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let target = $state<{ saved: SavedProject; stand: Stand } | null>(null);
  let parent = $state("");
  let withHistory = $state(false);
  let importFile = $state<string | null>(null);

  const lost = $derived(data ? orphans(data) : []);

  async function load() {
    try {
      data = await backup.overview();
    } catch (err) {
      error = String(err);
    }
  }

  async function attempt(work: () => Promise<unknown>) {
    busy = true;
    error = null;
    notice = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      await load();
    }
  }

  const saveSettings = (enabled: boolean, interval: Interval) => attempt(() => backup.save(enabled, interval));

  async function pickFolder() {
    const chosen = await pick({ directory: true, title: t("backup.folderPick") });
    if (typeof chosen === "string") await attempt(() => backup.setFolder(chosen));
  }

  function askRestore(saved: SavedProject, stand: Stand) {
    target = { saved, stand };
    parent = parentOf(saved.path);
    error = null;
  }

  async function pickParent() {
    const chosen = await pick({ directory: true, defaultPath: parent || undefined });
    if (typeof chosen === "string") parent = chosen;
  }

  async function restore() {
    const job = target;
    if (!job) return;
    await attempt(async () => {
      const project = await backup.restore(job.saved.dir, job.stand.time, parent.trim());
      target = null;
      await workspace.load();
      notice = t("backup.restored", { path: project.path });
    });
  }

  async function exportApp() {
    const day = new Date().toISOString().slice(0, 10);
    const file = await pickTarget({
      defaultPath: `devwerft-app-daten-${day}.json`,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!file) return;
    await attempt(async () => {
      const left = await backup.exportApp(file, withHistory, collectUi(localStorage));
      notice = [t("backup.appExported"), left.length ? t("backup.appLeftOut", { count: left.length }) : ""].join(" ").trim();
    });
  }

  async function pickImport() {
    const file = await pick({ defaultPath: data?.app_data_folder, filters: [{ name: "JSON", extensions: ["json", "age"] }] });
    if (typeof file === "string") importFile = file;
  }

  async function importApp() {
    const file = importFile;
    importFile = null;
    if (!file) return;
    await attempt(async () => {
      applyUi(localStorage, await backup.importApp(file));
      await backup.restart();
    });
  }

  const unlisten = backup.onChanged(load);
  onDestroy(() => unlisten.then((stop) => stop()).catch(() => {}));
  load();
</script>

{#snippet standList(saved: SavedProject | null)}
  {#if saved?.stands.length}
    <ul class="stands">
      {#each saved.stands as stand (stand.time)}
        <li>
          <span class="grow">
            <span>{formatStand(stand.time)}</span>
            <span class="ui-muted small">{stand.summary || t("backup.noCommit")}{stand.branch ? ` · ${stand.branch}` : ""}</span>
            {#if stand.skipped.length}
              <span class="small warn" title={t("backup.skippedWhy")}>{t("backup.skipped", { files: stand.skipped.join(", ") })}</span>
            {/if}
            {#if stand.data}<span class="ui-muted small">{t("backup.withData")}</span>{/if}
            {#if stand.partial}<span class="small warn">{t("backup.partial")}</span>{/if}
          </span>
          <button class="ui-btn" onclick={() => askRestore(saved, stand)}>{t("backup.restore")}</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="ui-muted small">{t("backup.noStands")}</p>
  {/if}
{/snippet}

<header>
  <h1>{t("backup.title")}</h1>
  <button class="ui-btn primary" disabled={busy || !data?.projects.length} onclick={() => attempt(() => backup.run())}>{t("backup.runAll")}</button>
</header>
<p class="ui-muted intro">{t("backup.intro")}</p>

{#if error && !target}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if data}
  {#if data.problem}<div class="notice error" role="alert"><Pointed text={said(data.problem)} /></div>{/if}
  <section class="ui-card">
    <div class="row between">
      <label class="switch">
        <input
          type="checkbox"
          checked={data.enabled}
          onchange={(e) => saveSettings(e.currentTarget.checked, data?.interval ?? "daily")}
        />
        <span>
          <strong>{t("backup.auto")}</strong>
          <span class="ui-muted small">{t("backup.autoText")}</span>
        </span>
      </label>
      <select
        value={data.interval}
        disabled={!data.enabled}
        aria-label={t("backup.interval")}
        onchange={(e) => saveSettings(true, e.currentTarget.value as Interval)}
      >
        <option value="daily">{t("backup.interval.daily")}</option>
        <option value="hourly">{t("backup.interval.hourly")}</option>
      </select>
    </div>
    <div class="row between folder">
      <span class="grow">
        <strong>{t("backup.folder")}</strong>
        <code>{data.folder}</code>
        <span class={["small", { warn: data.custom_folder && data.same_drive, "ui-muted": !data.custom_folder || !data.same_drive }]}>
          {t(!data.custom_folder ? "backup.folderSame" : data.same_drive ? "backup.folderSameDrive" : "backup.folderChosen")}
        </span>
      </span>
      <span class="row">
        {#if data.custom_folder}
          <button class="ui-btn" disabled={busy} onclick={() => attempt(() => backup.setFolder(null))}>{t("backup.folderDefault")}</button>
        {/if}
        <button class="ui-btn" disabled={busy} onclick={pickFolder}>{t("backup.folderPick")}</button>
      </span>
    </div>
    <ProtectPanel {data} onChanged={load} />
  </section>

  <h2>{t("backup.projects")}</h2>
  {#each data.projects as project (project.path)}
    {const state = $derived(health(project, data.enabled))}
    {const running = $derived(data.running.includes(project.path))}
    {const copies = $derived(savedOf(data, project.path))}
    {const saved = $derived(copies.at(0))}
    {const tried = $derived(project.rehearsal)}
    {const isOpen = $derived(expanded === project.path)}
    <section class="ui-card project">
      <div class="row between">
        <button class="toggle" aria-expanded={isOpen} onclick={() => (expanded = isOpen ? null : project.path)}>
          <span class={["arrow", { isOpen }]} aria-hidden="true">›</span>
          <span>
            <strong>{project.name}</strong>
            <span class="ui-muted small">
              {[
                project.last_ok ? t("backup.last", { when: relativeTime(project.last_ok) }) : "",
                saved ? t("backup.stands", { count: saved.stands.length }) : "",
                saved ? formatBytes(saved.bytes) : "",
                project.mirrors.length ? t("backup.mirrors", { count: project.mirrors.length }) : "",
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
          </span>
        </button>
        <span class="row">
          {#if project.missing}
            <span class="ui-badge ui-warn">{t("backup.missing")}</span>
          {:else}
            <span class="ui-badge {running ? 'ui-neutral' : badge[state]}">{running ? t("backup.running") : t(`backup.health.${state}`)}</span>
            <button class="ui-btn" disabled={busy || running} onclick={() => attempt(() => backup.run(project.path))}>{t("backup.run")}</button>
          {/if}
        </span>
      </div>
      {#if project.error}<p class="problem small"><Pointed text={said(project.error)} /></p>{/if}
      {#if tried.error}<p class="problem small"><Pointed text={t("backup.rehearseError", { reason: said(tried.error) })} /></p>{/if}
      {#if tried.replaced}<p class="warn small line">{t("backup.replaced", { when: formatStand(tried.replaced) })}</p>{/if}
      {#if isOpen}
        <div class="details">
          <label class="check">
            <input
              type="checkbox"
              checked={!project.excluded}
              onchange={(e) => {
                const excluded = !e.currentTarget.checked;
                attempt(() => backup.exclude(project.path, excluded));
              }}
            />
            {t("backup.exclude")}
          </label>
          {#each copies as copy (copy.dir)}
            {#if copies.length > 1}
              <strong class="small">{t(copy.damaged ? "backup.damaged" : copy.encrypted ? "backup.sealed" : "backup.open")}</strong>
            {/if}
            {@render standList(copy)}
          {:else}
            {@render standList(null)}
          {/each}
          {#if project.last_ok}
            <div class="row between">
              <span class="grow">
                {#if tried.last_ok}<span class="small">{t("backup.rehearsed", { when: relativeTime(tried.last_ok) })}</span>{/if}
                <span class="ui-muted small">{t("backup.rehearseText")}</span>
              </span>
              <button class="ui-btn" disabled={busy || running} onclick={() => attempt(() => backup.rehearse(project.path))}>{t("backup.rehearse")}</button>
            </div>
          {/if}
          {#if !project.missing}
            <MirrorPanel {project} running={data.running} paused={data.mirrors_paused} onChanged={load} {onNavigate} />
          {/if}
        </div>
      {/if}
    </section>
  {:else}
    <section class="ui-card"><p class="ui-muted">{t("backup.noProjects")}</p></section>
  {/each}

  {#if lost.length}
    <h2>{t("backup.orphans")}</h2>
    <p class="ui-muted small">{t("backup.orphansText")}</p>
    {#each lost as saved (saved.dir)}
      <section class="ui-card project">
        <strong>{saved.name}</strong>
        <span class="ui-muted small path">{saved.path} · {formatBytes(saved.bytes)}</span>
        {@render standList(saved)}
      </section>
    {/each}
  {/if}

  <h2>{t("backup.app")}</h2>
  <section class="ui-card">
    <p class="ui-muted first">{t("backup.appText")}</p>
    <label class="switch">
      <input type="checkbox" bind:checked={withHistory} />
      <span>
        <span>{t("backup.appHistory")}</span>
        <span class="ui-muted small">{t("backup.appHistoryText")}</span>
      </span>
    </label>
    <div class="row app-actions">
      <button class="ui-btn" disabled={busy} onclick={exportApp}>{t("backup.appExport")}</button>
      <button class="ui-btn" disabled={busy} onclick={pickImport}>{t("backup.appImport")}</button>
    </div>
  </section>
{:else if !error}
  <p class="ui-muted">{t("common.loading")}</p>
{/if}

<SpacePanel />

<Dialog open={!!target} label={t("backup.restoreTitle", { name: target?.saved.name ?? "" })} onClose={() => !busy && (target = null)}>
  {#if target}
    <h2 class="first">{t("backup.restoreTitle", { name: target.saved.name })}</h2>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    <p>{t("backup.restoreText", { when: formatStand(target.stand.time) })}</p>
    <label class="field">
      {t("backup.restoreParent")}
      <span class="row">
        <input type="text" class="grow" bind:value={parent} disabled={busy} />
        <button class="ui-btn" disabled={busy} onclick={pickParent}>{t("backup.browse")}</button>
      </span>
    </label>
    <p class="ui-muted small">{t("backup.ignored")}</p>
    <div class="row buttons">
      <button class="ui-btn" disabled={busy} onclick={() => (target = null)}>{t("common.cancel")}</button>
      <button class="ui-btn primary" disabled={busy || !parent.trim()} onclick={restore}>{busy ? t("backup.restoring") : t("backup.restoreGo")}</button>
    </div>
  {/if}
</Dialog>

<Dialog open={!!importFile} label={t("backup.appImportTitle")} onClose={() => (importFile = null)}>
  <h2 class="first">{t("backup.appImportTitle")}</h2>
  <p>{t("backup.appImportText")}</p>
  <p class="small path">{importFile}</p>
  <div class="row buttons">
    <button class="ui-btn" onclick={() => (importFile = null)}>{t("common.cancel")}</button>
    <button class="ui-btn primary" onclick={importApp}>{t("backup.appImportGo")}</button>
  </div>
</Dialog>

<style>
  .intro { margin: -8px 0 16px; max-width: 720px; }
  .row { gap: 10px; }
  .between { justify-content: space-between; }
  .small { font-size: 12px; }
  .folder { margin-top: 16px; padding-top: 16px; border-top: 1px solid var(--border); align-items: flex-end; }
  .grow { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  code { font-size: 12px; overflow-wrap: anywhere; }
  .path { display: block; overflow-wrap: anywhere; }
  .switch { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .switch input { margin-top: 3px; }
  .switch > span { display: flex; flex-direction: column; gap: 2px; }
  .check { display: flex; gap: 8px; align-items: center; cursor: pointer; }
  .project { margin-bottom: 10px; padding: 14px 16px; }
  .toggle { all: unset; flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; cursor: pointer; }
  .toggle:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 6px; }
  .toggle > span:last-child { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .arrow { font-size: 18px; color: var(--text-muted); transition: transform .15s; }
  .arrow.isOpen { transform: rotate(90deg); }
  .details { margin-top: 14px; padding-top: 14px; border-top: 1px solid var(--border); display: grid; gap: 14px; }
  .stands { list-style: none; margin: 0; padding: 0; max-height: 320px; overflow-y: auto; }
  .stands li { display: flex; align-items: center; gap: 10px; padding: 8px 4px 8px 0; border-top: 1px solid var(--border); }
  .stands li:first-child { border-top: 0; }
  .warn { color: var(--warn-fg); }
  .line { margin: 8px 0 0; }
  .problem { color: var(--err-fg); margin: 8px 0 0; }
  .first { margin-top: 0; }
  .field { display: flex; flex-direction: column; gap: 4px; font-weight: 500; }
  .app-actions { margin-top: 14px; }
  .buttons { justify-content: flex-end; margin-top: 18px; }
</style>
