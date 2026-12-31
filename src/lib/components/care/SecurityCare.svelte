<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { onDestroy } from "svelte";
  import BomSave from "./BomSave.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import {
    security,
    severityLabel,
    uncheckedText,
    type CiSystem,
    type SecurityCiPreview,
    type SecurityReport,
  } from "#lib/care";
  import {
    WATCH_INTERVALS,
    checkState,
    formatCursor,
    formatWatchTime,
    intervalLabel,
    isProjectExcluded,
    securityWatch,
    toggleProjectExcluded,
    triggerLabel,
    type WatchProjectStatus,
    type WatchSettings,
  } from "#lib/securityWatch";

  let { repo }: { repo: string } = $props();

  let report = $state<SecurityReport | null>(null);
  let preview = $state<SecurityCiPreview | null>(null);
  let watch = $state<WatchProjectStatus | null>(null);
  let busy = $state(false);
  let watchBusy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const problems = $derived(report ? report.vulnerabilities.length + report.secrets.length : 0);
  // Ohne Funde heißt es nur dann „keine Probleme“, wenn alles geprüft wurde.
  const partial = $derived(!!report && (report.unchecked.length > 0 || !!report.database_error));
  const watchProjectOn = $derived(watch ? !isProjectExcluded(watch.settings, repo) : true);
  const ecosystems = $derived(watch ? Object.entries(watch.feed.ecosystems).sort(([a], [b]) => a.localeCompare(b)) : []);

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function loadWatch() {
    watch = await securityWatch.status(repo).catch(() => null);
  }

  async function load() {
    [report, preview] = await Promise.all([security.scan(repo), security.ciPreview(repo, null)]);
    await loadWatch();
  }

  async function saveWatch(next: WatchSettings) {
    watchBusy = true;
    error = null;
    try {
      watch = await securityWatch.save(repo, next);
    } catch (err) {
      error = String(err);
      await loadWatch();
    } finally {
      watchBusy = false;
    }
  }

  async function runWatchNow() {
    watchBusy = true;
    error = null;
    try {
      watch = await securityWatch.runNow(repo);
    } catch (err) {
      error = String(err);
    } finally {
      watchBusy = false;
    }
  }

  async function syncFeedNow() {
    watchBusy = true;
    error = null;
    notice = null;
    try {
      const result = await securityWatch.syncFeed();
      if (result.errors.length) {
        error = t("secwatch.syncError", {
          errors: result.errors.map(([eco, msg]) => `${eco}: ${msg}`).join(" · "),
        });
      } else {
        notice = t("secwatch.syncDone", { count: result.new_count });
      }
      await loadWatch();
    } catch (err) {
      error = String(err);
    } finally {
      watchBusy = false;
    }
  }

  function changeSystem(event: Event) {
    const system = (event.target as HTMLSelectElement).value as CiSystem;
    run(async () => {
      preview = await security.ciPreview(repo, system);
    });
  }

  function writeCi() {
    if (!preview) return;
    const system = preview.system;
    run(async () => {
      const path = await security.ciWrite(repo, system);
      notice = t("security.ciWritten", { path });
      preview = await security.ciPreview(repo, system);
    });
  }

  const unlisten = securityWatch.onChanged((changedRepo) => {
    if (!changedRepo || changedRepo === repo) {
      void loadWatch();
    }
  });
  onDestroy(() => unlisten.then((stop) => stop()));

  run(load);
</script>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

<section class="card summary">
  <div>
    {#if !report}
      <strong>{t("security.checking")}</strong>
      <p class="muted">{t("security.checkingText")}</p>
    {:else if problems === 0 && partial}
      <strong>{t("security.partial")}</strong>
      <p class="muted">
        {report.database_error ? t("security.partialOffline") : t("security.partialText", { n: report.packages })}
      </p>
    {:else if problems === 0}
      <strong>{t("security.none")}</strong>
      <p class="muted">{t("security.noneText", { n: report.packages })}</p>
    {:else}
      <strong>
        {#if report.vulnerabilities.length}{t("security.vulns", { count: report.vulnerabilities.length })}{/if}
        {#if report.vulnerabilities.length && report.secrets.length} · {/if}
        {#if report.secrets.length}{t("security.secrets", { count: report.secrets.length })}{/if}
      </strong>
      <p class="muted">{t("security.checked", { n: report.packages })}</p>
    {/if}
  </div>
  <button class="secondary" onclick={() => run(load)} disabled={busy}>{busy && !report ? t("security.checking") : t("care.recheck")}</button>
</section>

{#if watch}
  <h2>{t("secwatch.title")}</h2>
  <section class="card watch">
    <div class="watch-head">
      <label class="switch">
        <input
          type="checkbox"
          checked={watch.settings.enabled}
          disabled={watchBusy}
          onchange={(e) => saveWatch({ ...watch!.settings, enabled: e.currentTarget.checked })}
        />
        <span>
          <strong>{t("secwatch.enable")}</strong>
          <span class="muted small block">{t("secwatch.enableText")}</span>
        </span>
      </label>
      <div class="watch-state">
        {#if watch.running}
          <span class="ui-badge ui-neutral">{t("secwatch.running")}</span>
        {:else if watch.feed_running}
          <span class="ui-badge ui-neutral">{t("secwatch.feedRunning")}</span>
        {:else if watch.paused && watch.settings.enabled}
          <span class="ui-badge ui-warn">{t("secwatch.paused")}</span>
        {:else if !watch.settings.enabled}
          <span class="ui-badge ui-neutral">{t("secwatch.off")}</span>
        {:else if !watch.watched}
          <span class="ui-badge ui-neutral">{t("secwatch.excluded")}</span>
        {:else if watch.next_check}
          <span class="muted small">{t("secwatch.next")}</span>
          <span>{formatWatchTime(watch.next_check)}</span>
        {/if}
      </div>
    </div>

    <div class="watch-controls">
      <label class="inline-field">
        <span class="muted small">{t("secwatch.interval")}</span>
        <select
          class="ui-input"
          value={watch.settings.interval_hours}
          disabled={watchBusy}
          onchange={(e) => saveWatch({ ...watch!.settings, interval_hours: Number(e.currentTarget.value) })}
        >
          {#each WATCH_INTERVALS as hours}
            <option value={hours}>{intervalLabel(hours)}</option>
          {/each}
        </select>
      </label>
      <label class="check">
        <input
          type="checkbox"
          checked={watchProjectOn}
          disabled={watchBusy}
          onchange={(e) => saveWatch(toggleProjectExcluded(watch!.settings, repo, e.currentTarget.checked))}
        />
        <span>{t("secwatch.watchProject")}</span>
      </label>
      <label class="check">
        <input
          type="checkbox"
          checked={watch.settings.notify}
          disabled={watchBusy}
          onchange={(e) => saveWatch({ ...watch!.settings, notify: e.currentTarget.checked })}
        />
        <span>{t("secwatch.notify")}</span>
      </label>
      <div class="watch-actions">
        <button class="secondary" onclick={syncFeedNow} disabled={watchBusy || watch.feed_running}>{t("secwatch.syncFeed")}</button>
        <button class="primary" onclick={runWatchNow} disabled={watchBusy || watch.running}>{t("secwatch.runNow")}</button>
      </div>
    </div>

    <div class="watch-grid">
      <div>
        <h3>{t("secwatch.dbTitle")}</h3>
        {#if watch.feed.updated}
          <p class="muted small db-updated">{t("secwatch.dbUpdated", { when: formatWatchTime(watch.feed.updated) })}</p>
        {/if}
        {#if ecosystems.length}
          <table class="mini">
            <thead>
              <tr>
                <th>{t("secwatch.colEcosystem")}</th>
                <th>{t("secwatch.colCursor")}</th>
                <th>{t("secwatch.colChecked")}</th>
                <th>{t("secwatch.colNew")}</th>
              </tr>
            </thead>
            <tbody>
              {#each ecosystems as [eco, entry] (eco)}
                <tr>
                  <td class="mono">{eco}</td>
                  <td class="mono">
                    {formatCursor(entry.cursor)}
                    {#if entry.truncated}<span class="ui-badge ui-warn">{t("secwatch.truncated")}</span>{/if}
                  </td>
                  <td>{formatWatchTime(entry.checked)}</td>
                  <td>{entry.last_new}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {:else}
          <p class="muted small">{t("secwatch.dbEmpty")}</p>
        {/if}
      </div>

      <div>
        <h3>{t("secwatch.historyTitle")}</h3>
        {#if watch.history.length}
          <ul class="watch-history">
            {#each watch.history as rec (rec.started + "-" + rec.trigger)}
              {@const state = checkState(rec)}
              <li>
                <div class="hist-row">
                  <strong>{formatWatchTime(rec.started)}</strong>
                  <span class="ui-badge ui-neutral">{triggerLabel(rec.trigger)}</span>
                  <span class="ui-badge {state === 'issues' ? 'ui-err' : state === 'partial' ? 'ui-warn' : 'ui-ok'}">
                    {#if state === "clean"}
                      {t("secwatch.clean")}
                    {:else if state === "partial"}
                      {t("secwatch.partial")}
                    {:else if rec.vulnerabilities.length > 0}
                      {t("secwatch.findings", { count: rec.vulnerabilities.length })}
                    {:else if rec.secrets.length > 0}
                      {t("secwatch.secrets", { count: rec.secrets.length })}
                    {:else}
                      {rec.errors.length}
                    {/if}
                  </span>
                </div>
                <div class="muted small">
                  {t("secwatch.packages", { count: rec.packages })}
                  {#if rec.unchecked.length > 0} · {t("secwatch.unchecked", { count: rec.unchecked.length })}{/if}
                  {#if rec.new_advisories > 0} · {t("secwatch.advisories", { count: rec.new_advisories })}{/if}
                  {#if rec.secrets.length > 0} · {t("secwatch.secrets", { count: rec.secrets.length })}{/if}
                </div>
                {#if rec.errors.length}
                  <div class="hist-err small">{rec.errors.join(" · ")}</div>
                {/if}
              </li>
            {/each}
          </ul>
        {:else}
          <p class="muted small">{t("secwatch.historyEmpty")}</p>
        {/if}
      </div>
    </div>
  </section>
{/if}

{#if report?.database_error}
  <div class="notice error" style="margin-top: 12px">{t("security.dbError", { error: report.database_error })}</div>
{/if}

{#if report && report.vulnerabilities.length}
  <h2>{t("security.vulnTitle")}</h2>
  <table class="sec vuln">
    <thead><tr><th>{t("security.colSeverity")}</th><th>{t("security.colPackage")}</th><th>{t("security.colProblem")}</th><th>{t("security.colFixed")}</th></tr></thead>
    <tbody>
      {#each report.vulnerabilities as v (v.id + v.package + v.version)}
        <tr>
          <td><span class="ui-badge {severityLabel[v.severity][1]}">{severityLabel[v.severity][0]}</span></td>
          <td><div class="mono">{v.package} {v.version}</div><div class="hint">{v.file}</div></td>
          <td><div>{v.summary || v.id}</div><div class="hint mono">{[v.id, ...v.aliases].slice(0, 2).join(" · ")}</div></td>
          <td class="mono">{v.fixed ?? t("security.open")}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="muted small">{t("security.fixHint")}</p>
{/if}

{#if report && report.secrets.length}
  <h2>{t("security.secretsTitle")}</h2>
  <table class="sec leak">
    <thead><tr><th>{t("security.colFile")}</th><th>{t("security.colKind")}</th><th>{t("security.colMatch")}</th></tr></thead>
    <tbody>
      {#each report.secrets as s (s.file + s.line)}
        <tr>
          <td class="mono">{s.file}:{s.line}</td>
          <td><span class="ui-badge ui-err">{s.rule}</span></td>
          <td class="mono preview">{s.preview}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="muted small">
    {t("security.secretsHint", { marker: "devwerft:ignore" })}
  </p>
{/if}

{#if report && report.unchecked.length}
  <h2>{t("security.uncheckedTitle")}</h2>
  <table class="sec open">
    <thead><tr><th>{t("security.colFile")}</th><th>{t("security.colReason")}</th></tr></thead>
    <tbody>
      {#each report.unchecked as u (u.file + u.reason)}
        <tr>
          <td class="mono path">{u.file}</td>
          <td>{uncheckedText(u)}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="muted small">{t("security.uncheckedHint")}</p>
{/if}

<h2>{t("bom.title")}</h2>
<section class="card"><BomSave path={repo} /></section>

{#if preview}
  <h2>{t("deps.ciTitle")}</h2>
  <section class="card">
    <div class="ci-head">
      <p class="muted">{t("security.ciText")}</p>
      <select aria-label="CI-System" onchange={changeSystem} value={preview.system} disabled={busy}>
        <option value="actions">GitHub, Gitea, Forgejo (Actions)</option>
        <option value="git-lab">GitLab CI</option>
      </select>
    </div>
    <div class="file-head mono">{preview.file.path}</div>
    <pre class="ci">{preview.file.content}</pre>
    <div class="row-end">
      {#if preview.exists}<span class="muted">{t("deps.exists")}</span>{/if}
      <button class="primary" onclick={writeCi} disabled={busy || preview.exists}>{t("deps.createFile")}</button>
    </div>
  </section>
{/if}

<style>
  .summary { display: flex; justify-content: space-between; align-items: center; gap: 24px; }
  .summary p { margin: 4px 0 0; }
  .summary button { white-space: nowrap; }
  .watch { display: grid; gap: 16px; }
  .watch-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .switch { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .switch input { margin-top: 3px; }
  .block { display: block; margin-top: 2px; }
  .watch-state { display: flex; flex-direction: column; align-items: flex-end; gap: 2px; text-align: right; }
  .watch-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 12px 18px; }
  .inline-field { display: flex; align-items: center; gap: 8px; }
  .inline-field select { padding: 5px 8px; }
  .check { display: flex; align-items: center; gap: 6px; cursor: pointer; }
  .watch-actions { display: flex; gap: 8px; margin-left: auto; }
  .watch-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; border-top: 1px solid #f4f4f5; padding-top: 14px; }
  .watch-grid h3 { font-size: 13px; margin: 0 0 8px; }
  .db-updated { margin: 0 0 8px; }
  table.mini { font-size: 12.5px; }
  table.mini th, table.mini td { padding: 6px 8px; }
  .watch-history { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
  .watch-history li { border: 1px solid #f4f4f5; border-radius: 8px; padding: 8px 10px; display: grid; gap: 4px; }
  .hist-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .hist-row .ui-badge:last-child { margin-left: auto; }
  .hist-err { color: var(--err-fg); }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .hint { color: var(--text-muted); font-size: 12px; margin-top: 2px; }
  .preview { word-break: break-all; }
  table.sec { table-layout: fixed; }
  table.sec th { white-space: nowrap; }
  table.vuln th:nth-child(1) { width: 96px; }
  table.vuln th:nth-child(2) { width: 190px; }
  table.vuln th:nth-child(4) { width: 110px; }
  table.open th:nth-child(1) { width: 40%; }
  .path { word-break: break-all; }
  table.leak th:nth-child(1) { width: 200px; }
  table.leak th:nth-child(2) { width: 190px; }
  .small { font-size: 12px; margin: 8px 0 0; }
  .watch .small { margin: 0; }
  .ci-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .ci-head p { margin: 0; max-width: 560px; }
  .file-head { margin-top: 16px; color: var(--text-muted); }
  pre.ci { margin: 6px 0 0; padding: 12px; background: #f4f4f5; border-radius: 8px; overflow: auto; max-height: 260px; font-size: 12px; }
  .row-end { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 12px; }
  @media (max-width: 960px) { .watch-grid { grid-template-columns: 1fr; } .watch-actions { margin-left: 0; } }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) pre.ci { background: #27272a; }
    :global(:root:not([data-theme="light"])) .watch-grid, :global(:root:not([data-theme="light"])) .watch-history li { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) pre.ci { background: #27272a; }
  :global(:root[data-theme="dark"]) .watch-grid, :global(:root[data-theme="dark"]) .watch-history li { border-color: #27272a; }
</style>
