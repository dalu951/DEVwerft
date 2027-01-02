<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { onDestroy } from "svelte";
  import { relativeTime } from "#lib/git";
  import { labels, t, type MessageKey, said } from "#lib/i18n/index.svelte";
  import {
    autopilot,
    formatWhen,
    type GlobalStatus,
    type Hold,
    type Outcome,
    type OwnVersion,
    type PackageStep,
    type ProjectStatus,
    type Settings,
  } from "#lib/autopilot";

  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import { invoke } from "#lib/tauri";
  import { usable } from "#lib/upgrade.svelte";

  let { repo }: { repo: string } = $props();

  let status = $state<ProjectStatus | null>(null);
  let global = $state<GlobalStatus | null>(null);
  let settings = $state<Settings | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const latest = $derived(status?.history[0] ?? null);
  const hours = Array.from({ length: 24 }, (_, h) => h);
  const days = [0, 1, 2, 3, 4, 5, 6];
  const area = labels<string>("autopilot.area");
  const areaName = (a: string) => (["dependencies", "security", "branches", "triage", "guide", "git"].includes(a) ? area[a] : a);

  const hold = labels<Hold>("autopilot.hold");
  const outcome = labels<Outcome["kind"]>("autopilot.outcome");
  // Dann ist der Schalter aus, und das soll man auch später noch verstehen.
  const stopped = $derived(
    !settings?.merge_updates && ["red", "taken-back"].includes(status?.merged[0]?.outcome.kind ?? ""),
  );

  const version = $derived(settings?.enabled && settings.prepare_versions ? (status?.version ?? null) : null);
  function reason({ why }: OwnVersion): string {
    switch (why.kind) {
      case "security":
        return t("autopilot.why.security");
      case "many":
        return t("autopilot.why.many", { count: why.count });
      case "waiting":
        return t("autopilot.why.waiting", { days: why.days });
    }
  }

  async function load() {
    try {
      const [s, g] = await Promise.all([autopilot.status(repo), autopilot.global()]);
      status = s;
      global = g;
      settings = { ...s.settings };
    } catch (err) {
      error = String(err);
    }
  }

  // Aufräumen kostet, deshalb wählt der Mensch dafür selbst einen Agenten.
  let agents = $state<HarnessInfo[]>([]);
  invoke<HarnessInfo[]>("harnesses")
    .then((all) => (agents = usable(all)))
    .catch((err) => (error = String(err)));

  function setTidy(kind: HarnessKind | null) {
    if (settings) settings.tidy = kind;
    void save();
  }

  async function save() {
    if (!settings) return;
    error = null;
    try {
      status = await autopilot.save(repo, $state.snapshot(settings));
      global = await autopilot.global();
    } catch (err) {
      error = String(err);
    }
  }

  async function saveGlobal(change: Partial<GlobalStatus>) {
    if (!global) return;
    error = null;
    try {
      global = await autopilot.setGlobal({ ...global, ...change });
      status = await autopilot.status(repo);
    } catch (err) {
      error = String(err);
      await load();
    }
  }

  async function unshelve(step: PackageStep) {
    error = null;
    try {
      status = await autopilot.unshelve(repo, step);
    } catch (err) {
      error = String(err);
    }
  }

  async function runNow() {
    busy = true;
    error = null;
    try {
      await autopilot.runNow(repo);
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      await load();
    }
  }

  const proposes = $derived(!!settings?.enabled && settings.propose_updates && settings.dependencies);
  // Warum der offene Vorschlag wartet. Ohne eigenes Zusammenführen zählt nur, was die Suche tut.
  const waiting = $derived.by((): Hold | "stuck" | null => {
    const pending = status?.pending;
    if (!pending || !proposes || !settings) return null;
    if (settings.mend_updates && pending.search) return "searching";
    if (pending.stuck && (!settings.merge_updates || pending.hold === "ci-red")) return "stuck";
    return settings.merge_updates ? pending.hold : null;
  });

  // Läufe im Hintergrund (Zeitplan, Tray) aktualisieren die Ansicht.
  const unlisten = autopilot.onChanged((path) => {
    if (!path || path === repo) {
      autopilot
        .status(repo)
        .then((s) => {
          status = s;
          settings = { ...s.settings };
        })
        .catch(() => {});
      autopilot.global().then((g) => (global = g)).catch(() => {});
    }
  });
  onDestroy(() => unlisten.then((stop) => stop()).catch(() => {}));

  load();
</script>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

{#if settings && status && global}
  <section class="card head">
    <label class="switch">
      <input type="checkbox" bind:checked={settings.enabled} onchange={save} />
      <span>
        <strong>{t("autopilot.enable")}</strong>
        <span class="muted small">{t("autopilot.enableText")}</span>
      </span>
    </label>
    <div class="when">
      {#if status.running || busy}
        <span class="ui-badge ui-neutral">{t("autopilot.running")}</span>
      {:else if global.paused && settings.enabled}
        <span class="ui-badge ui-warn">{t("autopilot.paused")}</span>
      {:else if status.next_run}
        <span class="muted small">{t("autopilot.next")}</span>
        <span>{formatWhen(status.next_run)}</span>
      {:else}
        <span class="muted small">{t("autopilot.off")}</span>
      {/if}
    </div>
  </section>

  <div class="grid">
    <section class="card">
      <h3>{t("autopilot.schedule")}</h3>
      <div class="row">
        <select class="ui-input" bind:value={settings.frequency} onchange={save} aria-label={t("autopilot.frequency")}>
          <option value="daily">{t("autopilot.daily")}</option>
          <option value="weekly">{t("autopilot.weekly")}</option>
        </select>
        {#if settings.frequency === "weekly"}
          <select class="ui-input" bind:value={settings.weekday} onchange={save} aria-label={t("autopilot.weekday")}>
            {#each days as i}<option value={i}>{t(`autopilot.day.${i}` as MessageKey)}</option>{/each}
          </select>
        {/if}
        <span class="muted">{t("autopilot.at")}</span>
        <select class="ui-input" bind:value={settings.hour} onchange={save} aria-label={t("autopilot.time")}>
          {#each hours as h}<option value={h}>{String(h).padStart(2, "0")}:00</option>{/each}
        </select>
      </div>
      <p class="muted small">{t("autopilot.catchUp")}</p>

      <h3>{t("autopilot.checks")}</h3>
      <label class="check"><input type="checkbox" bind:checked={settings.dependencies} onchange={save} /> {t("autopilot.check.dependencies")}</label>
      <label class="check"><input type="checkbox" bind:checked={settings.security} onchange={save} /> {t("autopilot.check.security")}</label>
      <label class="check"><input type="checkbox" bind:checked={settings.branches} onchange={save} /> {t("autopilot.check.branches")}</label>
      <label class="check"><input type="checkbox" bind:checked={settings.triage} onchange={save} /> {t("autopilot.check.triage")}</label>
      <label class="check"><input type="checkbox" bind:checked={settings.guide} onchange={save} /> {t("autopilot.check.guide")}</label>
    </section>

    <section class="card">
      <h3>{t("autopilot.allowed")}</h3>
      <label class="check">
        <input type="checkbox" bind:checked={settings.propose_updates} onchange={save} disabled={!settings.dependencies} />
        <span>{t("autopilot.propose")}
          <span class="muted small block">{t("autopilot.proposeText")}</span>
        </span>
      </label>
      <label class="check">
        <input
          type="checkbox"
          bind:checked={settings.merge_updates}
          onchange={save}
          disabled={!settings.dependencies || !settings.propose_updates}
        />
        <span>{t("autopilot.merge")}
          <span class="muted small block">{t("autopilot.mergeText")}</span>
          {#if stopped}<span class="small block stopped">{t("autopilot.mergeStopped")}</span>{/if}
        </span>
      </label>
      <label class="check">
        <input
          type="checkbox"
          bind:checked={settings.mend_updates}
          onchange={save}
          disabled={!settings.dependencies || !settings.propose_updates}
        />
        <span>{t("autopilot.mend")}
          <span class="muted small block">{t("autopilot.mendText", { count: status.most_runs })}</span>
        </span>
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={settings.prepare_versions} onchange={save} />
        <span>{t("autopilot.version")}
          <span class="muted small block">{t("autopilot.versionText")}</span>
        </span>
      </label>
      <label class="check">
        <input
          type="checkbox"
          checked={!!settings.tidy}
          disabled={!settings.tidy && !agents.length}
          onchange={(e) => setTidy(e.currentTarget.checked ? agents[0].kind : null)}
        />
        <span>{t("autopilot.tidy")}
          <span class="muted small block">{t(agents.length || settings.tidy ? "autopilot.tidyText" : "health.noAgent")}</span>
        </span>
      </label>
      {#if settings.tidy}
        <label class="who">
          {t("autopilot.tidyAgent")}
          <select class="ui-input" value={settings.tidy} onchange={(e) => setTidy(e.currentTarget.value as HarnessKind)}>
            {#each agents as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
            {#if !agents.some((h) => h.kind === settings?.tidy)}<option value={settings.tidy}>{settings.tidy}</option>{/if}
          </select>
        </label>
      {/if}
      <label class="check">
        <input type="checkbox" bind:checked={settings.notify} onchange={save} />
        <span>{t("autopilot.notify")}
          <span class="muted small block">{t("autopilot.notifyText")}</span>
        </span>
      </label>

      <h3>{t("autopilot.global")}</h3>
      <label class="check">
        <input type="checkbox" checked={global.background} onchange={(e) => saveGlobal({ background: e.currentTarget.checked })} />
        <span>{t("autopilot.background")}</span>
      </label>
      <label class="check">
        <input type="checkbox" checked={global.autostart} onchange={(e) => saveGlobal({ autostart: e.currentTarget.checked })} />
        <span>{t("autopilot.autostart")}</span>
      </label>
      <label class="check">
        <input type="checkbox" checked={global.paused} onchange={(e) => saveGlobal({ paused: e.currentTarget.checked })} />
        <span>{t("autopilot.pause")}</span>
      </label>
    </section>
  </div>

  <div class="history-head">
    <h3>{t("autopilot.history")}</h3>
    <button class="secondary" onclick={runNow} disabled={busy || status.running}>{t("autopilot.runNow")}</button>
  </div>

  {#if version?.landed}
    <section class="card run">
      <a href={version.url} target="_blank" rel="noreferrer">{t("autopilot.versionLanded", { tag: version.tag })}</a>
    </section>
  {:else if version}
    <section class="card run">
      <a href={version.url} target="_blank" rel="noreferrer">{t("autopilot.versionReady", { tag: version.tag })}</a>
      <p class="muted small why">
        {#if version.conflict}
          {t("autopilot.versionConflict")}
        {:else}
          {reason(version)}
          {#if version.touched}{t("autopilot.versionTouched")}{/if}
        {/if}
      </p>
    </section>
  {/if}
  {#if waiting && status.pending}
    <section class="card run">
      <a href={status.pending.url} target="_blank" rel="noreferrer">{status.pending.title}</a>
      <p class="muted small why">
        {waiting === "stuck" ? t("autopilot.stuck") : hold[waiting]}
        {#if waiting === "searching"}
          {t("autopilot.searchRuns", { count: status.pending.runs, most: status.most_runs })}
        {/if}
        {#if waiting === "major" && status.pending.size.kind === "major"}
          {status.pending.size.packages.slice(0, 5).join(", ")}{status.pending.size.packages.length > 5 ? " …" : ""}
        {/if}
      </p>
    </section>
  {/if}
  {#if status.shelved.length}
    <section class="card run">
      <strong>{t("autopilot.shelved")}</strong>
      <p class="muted small why">{t("autopilot.shelvedText")}</p>
      <ul>
        {#each status.shelved as s (`${s.step.ecosystem}/${s.step.name}`)}
          <li class="warning shelf">
            <span>
              {s.step.name}
              <span class="muted">{s.step.from.join(", ")} → {s.step.to.join(", ")}</span>
              <span class="muted small block">
                {relativeTime(s.at)}{#if s.checks.length}, {t("autopilot.shelvedChecks", { checks: s.checks.join(", ") })}{/if}
                <a href={s.url} target="_blank" rel="noreferrer">{t("autopilot.shelvedProposal")}</a>
              </span>
            </span>
            <button
              class="secondary"
              onclick={() => unshelve(s.step)}
              aria-label={t("autopilot.unshelveNamed", { name: s.step.name })}>{t("autopilot.unshelve")}</button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
  {#if status.merged.length}
    <section class="card run">
      <strong>{t("autopilot.merged")}</strong>
      <ul>
        {#each status.merged as m (`${m.number}-${m.at}`)}
          <li class:critical={m.outcome.kind === "red" || m.outcome.kind === "taken-back"}>
            <span class="area">{relativeTime(m.at)}</span>
            <a href={m.url} target="_blank" rel="noreferrer">{m.title}</a>
            <span class="muted small block">
              {outcome[m.outcome.kind]}
              {#if m.outcome.kind === "taken-back"}
                <a href={m.outcome.url} target="_blank" rel="noreferrer">{t("autopilot.takeBack")}</a>
              {/if}
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if !latest}
    <section class="card empty">
      <p><strong>{t("autopilot.noRuns")}</strong></p>
      <p class="muted">{t("autopilot.noRunsText")}</p>
    </section>
  {:else}
    {#each status.history as run, i (`${run.started}-${i}`)}
      <section class="card run" class:old={i > 0}>
        <div class="run-head">
          <strong>{relativeTime(run.started)}</strong>
          <span class="muted small">{run.scheduled ? t("autopilot.scheduled") : t("autopilot.manual")}</span>
          {#if run.findings.length === 0 && !run.proposal}
            <span class="ui-badge ui-ok">{t("autopilot.allGood")}</span>
          {:else if run.findings.some((f) => f.level === "critical")}
            <span class="ui-badge ui-err">{t("autopilot.lookAtIt")}</span>
          {:else if run.findings.some((f) => f.level === "warning")}
            <span class="ui-badge ui-warn">{t("autopilot.warnings")}</span>
          {:else}
            <span class="ui-badge ui-neutral">{t("autopilot.hints", { count: run.findings.length })}</span>
          {/if}
        </div>
        {#if run.proposal}
          <p class="proposal">
            {run.proposal.existing ? t("autopilot.openProposal") : t("autopilot.newProposal")}:
            <a href={run.proposal.url} target="_blank" rel="noreferrer">{run.proposal.title}</a>
          </p>
        {/if}
        {#if i === 0 && run.findings.length}
          <ul>
            {#each run.findings as f (f.key)}
              <li class={f.level}><span class="area">{areaName(f.area)}</span> {said(f.text)}</li>
            {/each}
          </ul>
        {/if}
      </section>
    {/each}
  {/if}
{/if}

<style>
  .who { display: flex; align-items: center; gap: 8px; margin: 0 0 10px 26px; font-size: 13px; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 16px; margin-bottom: 16px; }
  .switch { display: flex; gap: 12px; align-items: flex-start; cursor: pointer; }
  .switch input { margin-top: 4px; }
  .switch > span { display: flex; flex-direction: column; gap: 2px; }
  .when { display: flex; flex-direction: column; align-items: flex-end; text-align: right; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
  h3 { font-size: 13px; font-weight: 600; margin: 0 0 10px; }
  .card h3:not(:first-child) { margin-top: 18px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .row select { width: auto; padding: 6px 8px; }
  .check { display: flex; gap: 8px; align-items: flex-start; margin: 6px 0; cursor: pointer; }
  .check input { margin-top: 3px; }
  .small { font-size: 12px; }
  .block { display: block; margin-top: 2px; }
  .muted { color: var(--text-muted); }
  .history-head { display: flex; justify-content: space-between; align-items: center; margin: 24px 0 10px; }
  .history-head h3 { margin: 0; }
  .run { margin-bottom: 8px; padding: 14px 16px; }
  .run.old { padding: 10px 16px; }
  .run-head { display: flex; gap: 10px; align-items: center; }
  .run-head .ui-badge { margin-left: auto; }
  .proposal { margin: 8px 0 0; }
  .proposal a, .run a { color: var(--accent); }
  .why { margin: 4px 0 0; }
  .stopped { color: var(--warn-fg); margin-top: 2px; }
  ul { list-style: none; padding: 0; margin: 10px 0 0; display: flex; flex-direction: column; gap: 6px; }
  li { padding-left: 10px; border-left: 3px solid #d4d4d8; }
  li.warning { border-color: #eab308; }
  li.critical { border-color: #dc2626; }
  .shelf { display: flex; justify-content: space-between; align-items: center; gap: 12px; overflow-wrap: anywhere; }
  .shelf button { flex-shrink: 0; }
  .area { color: var(--text-muted); font-size: 12px; margin-right: 6px; }
  @media (max-width: 1000px) { .grid { grid-template-columns: 1fr; } }
</style>
