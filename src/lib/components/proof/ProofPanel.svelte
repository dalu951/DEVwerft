<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Im Bereich „Prüfen“: verlorene Tests sofort, eingebaute Fehler auf Wunsch (ADR-0083).
  import { untrack } from "svelte";
  import { openInEditor } from "#lib/files.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import { MINUTES, activityText, lacking, proofApi, type Look, type ProofView } from "#lib/proof.svelte";
  import AlarmList from "./AlarmList.svelte";
  import ProofResult from "./ProofResult.svelte";

  let {
    project,
    version,
    onSendToAgent,
  }: { project: string; /** Ändert sich, wenn neu nachgesehen werden soll. */ version: number; onSendToAgent: (prompt: string) => void } = $props();

  let look = $state<Look | null>(null);
  let view = $state<ProofView | null>(null);
  let minutes = $state<number>(MINUTES[1]);
  let starting = $state(false);
  let stopping = $state(false);
  let error = $state<string | null>(null);

  const fixable = $derived(!view?.running && (!!look?.alarms.length || (!!view && lacking(view.state))));

  async function refresh() {
    view = await proofApi.view(project).catch(() => null);
    if (!view?.running) stopping = false;
  }

  $effect(() => {
    void version;
    let current = true;
    // Ohne Git-Repository gibt es kein Vorher und damit nichts zu melden.
    proofApi.look(project).then((found) => current && (look = found), () => current && (look = null));
    return () => void (current = false);
  });

  $effect(() => {
    const path = project;
    untrack(refresh);
    const stop = proofApi.onChanged(path, () => void refresh());
    return () => void stop.then((off) => off()).catch(() => {});
  });

  async function start() {
    starting = true;
    error = null;
    try {
      await proofApi.start(project, minutes);
      await refresh();
    } catch (err) {
      error = String(err);
    } finally {
      starting = false;
    }
  }

  function stop() {
    stopping = true;
    void proofApi.stop(project);
  }

  async function improve() {
    error = null;
    try {
      const brief = await proofApi.brief(project);
      // Der Auftrag ist weitergegeben, das alte Ergebnis gilt danach nicht mehr.
      if (brief) {
        await proofApi.clear(project);
        onSendToAgent(brief);
      }
    } catch (err) {
      error = String(err);
    }
  }
</script>

{#if look && (look.alarms.length || look.testable || view)}
  <section class="card panel" aria-label={t("proof.title")}>
    <div class="head">
      <h3>{t("proof.title")}</h3>
      <span class="muted">{look.base.branch ? t("proof.sinceBranch", { branch: look.base.branch }) : t("proof.sinceCommit")}</span>
    </div>
    <AlarmList items={look.alarms} />
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    {#if view?.error}<div class="notice error" role="alert"><Pointed text={said(view.error)} /></div>{/if}
    {#if view?.running}
      <div class="now" role="status">
        <span class="spinner" aria-hidden="true"></span>
        <strong>{activityText(view.state)}</strong>
        <button class="secondary" onclick={stop} disabled={stopping}>{stopping ? t("proof.stopping") : t("proof.stop")}</button>
      </div>
    {/if}
    {#if view && (view.state.outcome || view.state.faults.length)}
      <ProofResult state={view.state} onOpen={(path, line) => openInEditor(project, path, line)} />
    {:else if !view}
      <p class="muted">{look.testable ? t("proof.intro") : t("proof.nothingYet")}</p>
    {/if}
    {#if !view?.running && (look.testable || fixable)}
      <div class="buttons">
        {#if fixable}<button class="primary" onclick={improve}>{t("proof.improve")}</button>{/if}
        {#if look.testable}
          <button class={fixable ? "secondary" : "primary"} onclick={start} disabled={starting}>{view ? t("proof.again") : t("proof.start")}</button>
          <label class="muted">
            {t("proof.minutes")}
            <select class="ui-input" bind:value={minutes}>
              {#each MINUTES as n (n)}<option value={n}>{t("proof.minutesOption", { n })}</option>{/each}
            </select>
          </label>
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  .panel { display: flex; flex-direction: column; gap: 10px; padding: 14px 20px; margin-bottom: 16px; }
  .panel p, .panel h3 { margin: 0; }
  .panel h3 { font-size: 15px; }
  .panel .notice { margin: 0; }
  .head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: baseline; gap: 4px 12px; }
  .muted { font-size: 13px; }
  .now { display: flex; align-items: center; gap: 12px; font-size: 13px; }
  .now strong { flex: 1; min-width: 0; }
  .spinner { width: 16px; height: 16px; flex: none; border: 2px solid var(--border); border-top-color: var(--accent); border-radius: 50%; animation: turn 0.9s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  .buttons { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  label { display: flex; align-items: center; gap: 6px; }
  select { width: auto; }
</style>
