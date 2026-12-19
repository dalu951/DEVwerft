<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { security, severityLabel, type CiSystem, type SecurityCiPreview, type SecurityReport } from "$lib/care";

  let { repo }: { repo: string } = $props();

  let report = $state<SecurityReport | null>(null);
  let preview = $state<SecurityCiPreview | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const problems = $derived(report ? report.vulnerabilities.length + report.secrets.length : 0);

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

  async function load() {
    [report, preview] = await Promise.all([security.scan(repo), security.ciPreview(repo, null)]);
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

  run(load);
</script>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

<section class="card summary">
  <div>
    {#if !report}
      <strong>{t("security.checking")}</strong>
      <p class="muted">{t("security.checkingText")}</p>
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
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .hint { color: #71717a; font-size: 12px; margin-top: 2px; }
  .preview { word-break: break-all; }
  table.sec { table-layout: fixed; }
  table.sec th { white-space: nowrap; }
  table.vuln th:nth-child(1) { width: 96px; }
  table.vuln th:nth-child(2) { width: 190px; }
  table.vuln th:nth-child(4) { width: 110px; }
  table.leak th:nth-child(1) { width: 200px; }
  table.leak th:nth-child(2) { width: 190px; }
  .small { font-size: 12px; margin: 8px 0 0; }
  .ci-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .ci-head p { margin: 0; max-width: 560px; }
  .file-head { margin-top: 16px; color: #71717a; }
  pre.ci { margin: 6px 0 0; padding: 12px; background: #f4f4f5; border-radius: 8px; overflow: auto; max-height: 260px; font-size: 12px; }
  .row-end { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 12px; }
  @media (prefers-color-scheme: dark) { pre.ci { background: #27272a; } }
</style>
