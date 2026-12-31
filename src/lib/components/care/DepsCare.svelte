<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import {
    COOLDOWN_DAYS,
    day,
    deps,
    ecosystemLabel,
    heldText,
    isReady,
    type CiPreview,
    type ForgeFlavor,
    type ProjectReport,
  } from "#lib/care";

  import LicenseCare from "#lib/components/care/LicenseCare.svelte";
  import UpgradeDialog from "#lib/components/upgrade/UpgradeDialog.svelte";
  import UpgradePanel from "#lib/components/upgrade/UpgradePanel.svelte";
  import { canJump, type Jump } from "#lib/upgrade.svelte";

  let { repo }: { repo: string } = $props();

  let reports = $state<ProjectReport[]>([]);
  let preview = $state<CiPreview | null>(null);
  let loaded = $state(false);
  let busy = $state(false);
  let working = $state<string | null>(null);
  let days = $state<number | null>(null);
  let error = $state<string | null>(null);
  /** Die neue Hauptversion, für die gerade der Dialog offen ist. */
  let jump = $state<Jump | null>(null);
  let started = $state(0);
  /** Je Projekt läuft nur eine Umstellung. */
  let jumping = $state(false);
  let notice = $state<string | null>(null);

  const all = $derived(reports.flatMap((r) => r.outdated));
  const compatible = $derived(all.filter(isReady).length);
  const waiting = $derived(all.filter((o) => o.ready_on).length);
  const major = $derived(all.filter((o) => o.kind === "major").length);
  // Auch eine von Hand eingetragene Frist soll sichtbar bleiben.
  const choices = $derived(
    days === null || COOLDOWN_DAYS.includes(days) ? COOLDOWN_DAYS : [...COOLDOWN_DAYS, days].sort((a, b) => a - b),
  );

  async function run(label: string, action: () => Promise<void>) {
    busy = true;
    working = label;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      working = null;
    }
  }

  async function load() {
    [reports, preview] = await Promise.all([deps.check(repo), deps.ciPreview(repo, null)]);
    loaded = true;
  }

  function changeCooldown(event: Event) {
    const chosen = Number((event.target as HTMLSelectElement).value);
    run(t("deps.checking"), async () => {
      await deps.setCooldown(chosen);
      days = chosen;
      await load();
    });
  }

  function update() {
    run(t("deps.updating"), async () => {
      const outcome = await deps.update(repo);
      notice = t("deps.committed", { branch: outcome.branch, files: outcome.files.join(", ") });
      if (outcome.held.length) {
        notice += ` ${t("deps.held", { list: outcome.held.map(heldText).join(", ") })}`;
      }
      if (outcome.skipped.length) {
        const list = outcome.skipped.map((s) => `${ecosystemLabel[s.project.ecosystem]} /${s.project.dir} (${said(s.reason)})`);
        notice += ` ${t("deps.skipped", { list: list.join(", ") })}`;
      }
      await load();
    });
  }

  function changeFlavor(event: Event) {
    const flavor = (event.target as HTMLSelectElement).value as ForgeFlavor;
    run(t("deps.loading"), async () => {
      preview = await deps.ciPreview(repo, flavor);
    });
  }

  function writeCi() {
    if (!preview) return;
    const flavor = preview.flavor;
    run(t("deps.writing"), async () => {
      const path = await deps.ciWrite(repo, flavor);
      notice = t("deps.ciWritten", { path });
      preview = await deps.ciPreview(repo, flavor);
    });
  }

  deps
    .cooldown()
    .then((cooldown) => (days = cooldown.days))
    .catch((err) => (error = String(err)));
  run(t("deps.checking"), load);
</script>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status"><Pointed text={notice} /></div>{/if}

<UpgradePanel project={repo} version={started} onRunning={(running) => (jumping = running)} />

<section class="card summary">
  <div>
    {#if !loaded}
      <strong>{working ?? t("deps.checkingShort")}</strong>
      <p class="muted">{t("deps.asking")}</p>
    {:else if reports.length === 0}
      <strong>{t("deps.noManager")}</strong>
      <p class="muted">{t("deps.supported")}</p>
    {:else if compatible === 0}
      <strong>{waiting ? t("deps.onlyWaiting") : t("deps.upToDate")}</strong>
      <p class="muted">
        {#if waiting}{t("deps.waitingCount", { count: waiting })} {/if}
        {#if major}{t("deps.major", { count: major })}
        {:else if !waiting}{t("deps.noNewer")}{/if}
      </p>
    {:else}
      <strong>{t("deps.compatible", { count: compatible })}</strong>
      <p class="muted">
        {#if major}{t("deps.major", { count: major })} {/if}
        {#if waiting}{t("deps.waitingCount", { count: waiting })} {/if}
        {t("deps.ownBranch")}
      </p>
    {/if}
  </div>
  <div class="summary-actions">
    <button class="secondary" onclick={() => run(t("deps.checking"), load)} disabled={busy}>{t("care.recheck")}</button>
    <button class="primary" onclick={update} disabled={busy || compatible === 0}>
      {working === t("deps.updating") ? working : t("deps.safeUpdate")}
    </button>
  </div>
</section>

<section class="card summary">
  <label for="deps-cooldown">
    <strong>{t("deps.cooldown")}</strong>
    <span class="muted hint" id="deps-cooldown-hint">{t("deps.cooldownHint")}</span>
  </label>
  <select
    id="deps-cooldown"
    aria-describedby="deps-cooldown-hint"
    value={days}
    onchange={changeCooldown}
    disabled={busy || days === null}
  >
    {#each choices as choice (choice)}
      <option value={choice}>{choice ? t("deps.days", { count: choice }) : t("deps.cooldownOff")}</option>
    {/each}
  </select>
</section>

{#each reports as report (report.project.ecosystem + report.project.dir)}
  <h2>{ecosystemLabel[report.project.ecosystem]} <span class="muted dir">/{report.project.dir}</span></h2>
  {#if report.error}
    <div class="notice error">{said(report.error)}</div>
  {:else if !report.pinned}
    <p class="muted">{t("deps.unpinned")}</p>
  {:else if report.outdated.length === 0}
    <p class="muted">{t("deps.current")}</p>
  {:else}
    <table class="deps">
      <thead><tr><th>{t("deps.colPackage")}</th><th>{t("deps.colInstalled")}</th><th>{t("deps.colAvailable")}</th><th>{t("deps.colKind")}</th></tr></thead>
      <tbody>
        {#each report.outdated as o (o.name + o.kind)}
          <tr>
            <td class="mono">{o.name}</td>
            <td class="mono">{o.current}</td>
            <td class="mono">{o.target}</td>
            <td>
              {#if o.ready_on}<span class="ui-badge ui-neutral">{t("deps.waiting", { date: day(o.ready_on) })}</span>
              {:else if o.security}<span class="ui-badge ui-ok">{t("deps.security")}</span>
              {:else if o.kind === "compatible"}<span class="ui-badge ui-ok">{t("deps.inRange")}</span>
              {:else}<span class="ui-badge ui-warn">{t("deps.newMajor")}</span>{/if}
              {#if canJump(report, o)}
                <button
                  class="secondary jump"
                  onclick={() => (jump = { project: report.project, name: o.name, current: o.current, target: o.target })}
                  disabled={jumping || !!o.ready_on}
                  aria-label={t("upgrade.openLabel", { name: o.name, target: o.target })}>{t("upgrade.open")}</button
                >
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/each}

<LicenseCare {repo} />

{#if preview}
  <h2>{t("deps.ciTitle")}</h2>
  <section class="card">
    <div class="ci-head">
      <p class="muted">
        {t("deps.ciText")}
      </p>
      <select aria-label={t("deps.forge")} onchange={changeFlavor} value={preview.flavor} disabled={busy}>
        <option value="git-hub">GitHub (Dependabot)</option>
        <option value="other">Gitea, Forgejo, GitLab, Bitbucket (Renovate)</option>
      </select>
    </div>
    <div class="file-head mono">{preview.file.path}</div>
    <pre class="ci">{preview.file.content}</pre>
    <div class="summary-actions" style="justify-content: flex-end; margin-top: 12px">
      {#if preview.exists}<span class="muted">{t("deps.exists")}</span>{/if}
      <button class="primary" onclick={writeCi} disabled={busy || preview.exists}>{t("deps.createFile")}</button>
    </div>
    {#if preview.flavor === "other"}
      <p class="muted small">{t("deps.renovate")}</p>
    {/if}
  </section>
{/if}

{#if jump}
  <UpgradeDialog
    project={repo}
    {jump}
    onClose={() => (jump = null)}
    onStarted={() => {
      jump = null;
      started += 1;
    }}
  />
{/if}

<style>
  .summary { display: flex; justify-content: space-between; align-items: center; gap: 24px; }
  .summary p { margin: 4px 0 0; }
  .summary + .summary { margin-top: 12px; }
  .hint { display: block; margin-top: 4px; }
  .summary-actions { display: flex; gap: 8px; align-items: center; flex-shrink: 0; }
  .summary-actions button { white-space: nowrap; }
  table.deps { table-layout: fixed; }
  table.deps th:nth-child(1) { width: 32%; }
  table.deps th:nth-child(2), table.deps th:nth-child(3) { width: 16%; }
  .jump { margin: 2px 4px; padding: 3px 10px; font-size: 12.5px; }
  .dir { font-weight: 400; font-size: 13px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .ci-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .ci-head p { margin: 0; max-width: 560px; }
  .file-head { margin-top: 16px; color: var(--text-muted); }
  pre.ci { margin: 6px 0 0; padding: 12px; background: #f4f4f5; border-radius: 8px; overflow: auto; max-height: 260px; font-size: 12px; }
  .small { font-size: 12px; margin: 8px 0 0; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) pre.ci { background: #27272a; }
  }
  :global(:root[data-theme="dark"]) pre.ci { background: #27272a; }
</style>
