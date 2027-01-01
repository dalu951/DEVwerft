<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import AccountNote from "#lib/components/AccountNote.svelte";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import { onDestroy } from "svelte";
  import {
    STEPS,
    ciWatchApi,
    lastActivity,
    onFixEvent,
    onReport,
    sortShaky,
    stepLabel,
    stepStates,
    type CiReport,
    type WatchSettings,
  } from "#lib/ciwatch";
  import { toolLabel, type HarnessKind } from "#lib/harness";
  import { prTalksApi } from "#lib/prTalks";
  import { ciLabel } from "#lib/projects.svelte";
  import { t, said } from "#lib/i18n/index.svelte";

  let { path }: { path: string } = $props();

  let report = $state<CiReport | null>(null);
  let settings = $state<WatchSettings | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let open = $state<string | null>(null);
  let showSettings = $state(false);
  let copied = $state<string | null>(null);
  let canRerun = $state(false);
  /** Commit, dessen rote Läufe gerade neu gestartet wurden, und wie viele. */
  let rerun = $state<{ sha: string; count: number } | null>(null);

  const AGENTS: { kind: HarnessKind; label: string }[] = [
    { kind: "claude", label: "Claude Code" },
    { kind: "codex", label: "Codex" },
    { kind: "kimi", label: "Kimi Code" },
    { kind: "opencode", label: "OpenCode" },
    { kind: "gemini", label: "Gemini CLI" },
    { kind: "antigravity", label: "Antigravity CLI" },
    { kind: "qwen", label: "Qwen Code" },
  ];

  const ciState = $derived(report?.status?.state ?? "none");
  const fix = $derived(report?.fix ?? null);
  const steps = $derived(fix ? stepStates(fix.events) : {});
  const shaky = $derived(sortShaky(report?.shaky ?? []));
  const activity = $derived(fix?.running ? lastActivity(fix.events) : null);

  async function load() {
    try {
      report = await ciWatchApi.check(path);
      error = null;
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    void path;
    report = null;
    open = null;
    load();
    rerun = null;
    canRerun = false;
    prTalksApi.canRerunCi(path).then((can) => (canRerun = can)).catch(() => {});
    ciWatchApi.overview().then((o) => (settings = o.settings)).catch(() => {});
  });

  const unlisten = [
    onReport((r) => {
      if (r.path === path) report = r;
    }),
    onFixEvent(({ path: p, id, event }) => {
      if (p !== path || !report) return;
      const current = report.fix;
      if (!current || current.id !== id) {
        load();
        return;
      }
      current.events = [...current.events, event];
      if (event.kind === "finished") {
        current.running = false;
        current.outcome = event;
      }
      report = { ...report, fix: { ...current } };
    }),
  ];
  onDestroy(() => unlisten.forEach((u) => u.then((f) => f()).catch(() => {})));

  const repair = () => begin(() => ciWatchApi.fix(path));
  const steady = (name: string) => begin(() => ciWatchApi.steady(path, name));

  async function begin(start: () => Promise<CiReport>) {
    busy = true;
    try {
      report = await start();
      error = null;
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function restart(sha: string) {
    busy = true;
    try {
      rerun = { sha, count: await prTalksApi.rerunCi(path, sha) };
      error = null;
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function stop() {
    await ciWatchApi.stop(path).catch((err) => (error = String(err)));
  }

  async function dismissShaky(name: string) {
    await ciWatchApi.dismissShaky(path, name).catch((err) => (error = String(err)));
  }

  async function dismiss() {
    await ciWatchApi.dismiss(path);
    if (report) report = { ...report, fix: null };
  }

  async function save(change: Partial<WatchSettings>) {
    if (!settings) return;
    try {
      settings = await ciWatchApi.saveSettings({ ...settings, ...change });
    } catch (err) {
      error = String(err);
    }
  }

  async function copy(text: string) {
    await navigator.clipboard?.writeText(text);
    copied = text;
    setTimeout(() => (copied = null), 1500);
  }

  const badge = (s: string) =>
    s === "success" ? "ui-ok" : s === "failure" ? "ui-err" : s === "pending" ? "ui-warn" : "ui-neutral";
  const mark: Record<string, string> = { running: "…", done: "✓", failed: "✕", skipped: "–" };
</script>

<section class="ui-card" aria-labelledby="h-ci">
  <div class="card-head">
    <h2 id="h-ci">{t("ciwatch.title")}</h2>
    <div class="head-right">
      {#if report?.status}<span class="ui-badge {badge(ciState)}">{ciLabel[ciState]}</span>{/if}
      <button class="link small" onclick={() => (showSettings = !showSettings)} aria-expanded={showSettings}>{t("ciwatch.settings")}</button>
    </div>
  </div>

  {#if showSettings && settings}
    <div class="settings">
      <label class="switch">
        <input type="checkbox" checked={settings.auto_fix} onchange={(e) => save({ auto_fix: e.currentTarget.checked })} />
        <span>{t("ciwatch.autoFix")}</span>
      </label>
      <label class="row">
        <span class="ui-muted small">{t("ciwatch.agent")}</span>
        <select class="ui-input" value={settings.harness} onchange={(e) => save({ harness: e.currentTarget.value as HarnessKind })}>
          {#each AGENTS as agent (agent.kind)}<option value={agent.kind}>{agent.label}</option>{/each}
        </select>
      </label>
      <p class="ui-muted small">{t("ciwatch.settingsHint")}</p>
      {#if settings.auto_fix}<AccountNote harness={settings.harness} project={path} />{/if}
    </div>
  {/if}

  {#if error}<p class="err-text small" role="alert"><Pointed text={error} /></p>{/if}

  {#if !report}
    <p class="ui-muted">{t("ciwatch.loading")}</p>
  {:else if !report.status}
    <p class="ui-muted">
      <Pointed text={report.problem ? said(report.problem) : t("ciwatch.unknown")} />
    </p>
  {:else}
    <p class="ui-muted small">
      {t("ciwatch.checks", { count: report.status.total })}{report.status.failed ? `, ${t("ciwatch.red", { n: report.status.failed })}` : ""}{report.status.pending ? `, ${t("ciwatch.running", { n: report.status.pending })}` : ""}
      {report.branch ? ` · ${report.branch}` : ""}{report.sha ? ` @ ${report.sha.slice(0, 7)}` : ""}
    </p>

    {#if ciState === "failure"}
      <ul class="list">
        {#each report.failures as failure (failure.name)}
          <li class="failure">
            <div class="line">
              <span class="dot" aria-hidden="true"></span>
              <span class="grow">{failure.name}</span>
              {#if failure.excerpt}
                <button class="link small" aria-expanded={open === failure.name} onclick={() => (open = open === failure.name ? null : failure.name)}>
                  {open === failure.name ? t("ciwatch.logClose") : t("ciwatch.log")}
                </button>
              {/if}
              {#if failure.url}
                <button class="link small" onclick={() => copy(failure.url!)}>{copied === failure.url ? t("ciwatch.copied") : t("ciwatch.link")}</button>
              {/if}
            </div>
            <HiddenNotes items={failure.hidden} />
            {#if open === failure.name && failure.excerpt}
              <pre class="log">{failure.excerpt}</pre>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if fix}
      <div class={["fix", { ok: fix.outcome?.success, bad: fix.outcome && !fix.outcome.success }]}>
        <div class="fix-head">
          <strong>
            {#if fix.running}{t("ciwatch.fixRunning")}{:else if fix.outcome?.success}{t("ciwatch.fixDone")}{:else}{t("ciwatch.fixFailed")}{/if}
          </strong>
          {#if fix.running}
            <button class="ui-btn small-btn" onclick={stop}>{t("ciwatch.stop")}</button>
          {:else}
            <button class="link small" onclick={dismiss}>{t("ciwatch.dismiss")}</button>
          {/if}
        </div>
        <ol class="steps">
          {#each STEPS as step (step)}
            {const s = $derived(steps[step])}
            {#if !(step === "branch" && s?.state === "skipped")}
              <li class={s?.state ?? "todo"}>
                <span class="mark" aria-hidden="true">{s ? mark[s.state] : "○"}</span>
                <span>{stepLabel(step)}</span>
                {#if s?.detail && !(step === "fix" && s.state === "done")}<span class="ui-muted small detail" title={said(s.detail)}><Pointed text={said(s.detail)} /></span>{/if}
              </li>
            {/if}
          {/each}
        </ol>
        {#if activity}
          <p class="ui-muted small activity"><span class="pulse" aria-hidden="true"></span>{toolLabel(activity.tool)} {activity.detail}</p>
        {/if}
        {#if fix.outcome}
          <p class="small"><Pointed text={fix.outcome.success ? fix.outcome.summary : said(fix.outcome.summary)} /></p>
          {#if fix.outcome.pr_url}
            <button class="link small" onclick={() => copy(fix!.outcome!.pr_url!)}>{copied === fix.outcome.pr_url ? t("ciwatch.copied") : t("ciwatch.copyPr")}</button>
          {:else if fix.outcome.success}
            <p class="ui-muted small">{t("ciwatch.pushed")}</p>
          {/if}
        {/if}
      </div>
    {/if}

    {#if ciState === "failure" && !fix?.running && !fix?.outcome?.success}
      {#if report.hold}<p class="{report.undecided ? "ui-muted" : "warn-text"} small" role="status"><Pointed text={said(report.hold)} /></p>{/if}
      <button class="ui-btn primary" onclick={repair} disabled={busy}>{busy ? t("ciwatch.starting") : t("ciwatch.fixNow")}</button>
      {#if rerun && rerun.sha === report.sha}
        <p class="ui-muted small" role="status">{t("prTalks.rerun.done", { count: rerun.count })}</p>
      {:else if canRerun && report.sha && !report.undecided}
        <button class="ui-btn" onclick={() => restart(report!.sha!)} disabled={busy}>{t("prTalks.rerun")}</button>
      {/if}
    {:else if ciState === "success" && !fix}
      <p class="ui-muted small">{t("ciwatch.allGreen")}</p>
    {/if}

    {#if report.shaky.length}
      <div class="shaky">
        <h3>{t("ciwatch.shaky.title")}</h3>
        <p class="ui-muted small">{t("ciwatch.shaky.hint")}</p>
        {#each shaky.suggested as test (test.name)}
          <p class="small wrap">{t("ciwatch.shaky.suggest", { name: test.name, n: test.times })}</p>
          <div class="line">
            <button class="ui-btn small-btn" onclick={() => steady(test.name)} disabled={busy || fix?.running} aria-label="{t("ciwatch.shaky.fix")}: {test.name}">{t("ciwatch.shaky.fix")}</button>
            <button class="link small" onclick={() => dismissShaky(test.name)} aria-label="{t("ciwatch.shaky.dismiss")}: {test.name}">{t("ciwatch.shaky.dismiss")}</button>
          </div>
        {/each}
        {#if shaky.noted.length}
          <ul class="list">
            {#each shaky.noted as test (test.name)}
              <li class="line small"><span class="grow" title={test.name}>{test.name}</span><span class="ui-muted">{t("ciwatch.shaky.times", { count: test.times })}</span></li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
  {/if}
</section>

<style>
  .card-head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; margin-bottom: 8px; }
  .card-head h2 { margin: 0; }
  .head-right { display: flex; align-items: center; gap: 10px; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; font-size: 13px; }
  .link:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .small { font-size: 12px; }
  .err-text { color: var(--err-fg); }
  .warn-text { color: var(--warn-fg); margin: 8px 0; }
  .settings { display: grid; gap: 8px; padding: 12px; margin-bottom: 12px; border-radius: 10px; background: #fafafa; border: 1px solid #f4f4f5; }
  .settings p { margin: 0; }
  .switch, .row { display: flex; align-items: center; gap: 8px; }
  .row select { width: auto; }
  .list { list-style: none; margin: 8px 0 12px; padding: 0; }
  .failure { padding: 6px 0; border-bottom: 1px solid #f4f4f5; }
  .failure:last-child { border-bottom: 0; }
  .line { display: flex; align-items: center; gap: 10px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: #dc2626; flex: none; }
  .grow { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .log { margin: 8px 0 0; padding: 10px 12px; max-height: 260px; overflow: auto; font-size: 11.5px; line-height: 1.45; background: #18181b; color: #e4e4e7; border-radius: 8px; white-space: pre-wrap; word-break: break-word; }
  .shaky { margin-top: 12px; }
  .shaky h3 { margin: 0; font-size: 13px; }
  .shaky p { margin: 4px 0 8px; }
  .wrap { overflow-wrap: anywhere; }
  .fix { margin: 8px 0 12px; padding: 12px 14px; border-radius: 10px; border: 1px solid #e4e4e7; background: #fafafa; }
  .fix.ok { border-color: #bbf7d0; background: #f0fdf4; }
  .fix.bad { border-color: #fecaca; background: #fef2f2; }
  .fix-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .fix p { margin: 6px 0 0; }
  .small-btn { padding: 4px 10px; font-size: 12px; }
  .steps { list-style: none; padding: 0; margin: 10px 0 0; display: grid; gap: 4px; font-size: 13px; }
  .steps li { display: flex; gap: 8px; align-items: baseline; min-width: 0; }
  .steps li > span:nth-child(2) { flex: none; }
  .steps li.todo { color: var(--text-subtle); }
  .steps li.failed .mark { color: var(--err-fg); }
  .steps li.done .mark { color: var(--ok-fg); }
  .mark { width: 14px; text-align: center; flex: none; }
  .detail { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .activity { display: flex; align-items: center; gap: 8px; }
  .pulse { width: 8px; height: 8px; border-radius: 50%; background: #16a34a; flex: none; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { box-shadow: 0 0 0 5px rgba(22, 163, 74, 0.15); } }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .settings, :global(:root:not([data-theme="light"])) .fix { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .fix.ok { background: #052e16; border-color: #14532d; }
    :global(:root:not([data-theme="light"])) .fix.bad { background: #450a0a; border-color: #7f1d1d; }
    :global(:root:not([data-theme="light"])) .failure { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .settings, :global(:root[data-theme="dark"]) .fix { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .fix.ok { background: #052e16; border-color: #14532d; }
  :global(:root[data-theme="dark"]) .fix.bad { background: #450a0a; border-color: #7f1d1d; }
  :global(:root[data-theme="dark"]) .failure { border-color: #27272a; }
</style>
