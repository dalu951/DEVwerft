<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import {
    automationsApi,
    stateOf,
    stateTone,
    suggestedForm,
    triggerText,
    whenText,
    type Automation,
    type Form,
    type Overview,
    type Suggestion,
  } from "#lib/automations";
  import AccountNote from "#lib/components/AccountNote.svelte";
  import AutomationWords from "#lib/components/automations/AutomationWords.svelte";
  import AutomationForm from "#lib/components/automations/AutomationForm.svelte";
  import RunItem from "#lib/components/automations/RunItem.svelte";
  import BudgetHint from "#lib/components/BudgetHint.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { invoke } from "#lib/tauri";
  import type { HarnessInfo } from "#lib/harness";
  import { spentLine } from "#lib/history";
  import { t, said } from "#lib/i18n/index.svelte";
  import { inbox } from "#lib/inbox.svelte";

  // Eigene Automationen in Klartext (ADR-0077).
  let { project, onNavigate }: { project: string; onNavigate: (section: "Sitzungen") => void } = $props();

  let overview = $state<Overview | null>(null);
  let harnesses = $state<HarnessInfo[]>([]);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let editing = $state<{ automation: Automation | null; start: Partial<Form>; understood: boolean; suggestion?: string } | null>(null);
  let suggestion = $state<Suggestion | null>(null);
  /** Beschreibt der Mensch gerade eine neue Automation? */
  let describing = $state(false);
  let removing = $state<Automation | null>(null);

  // Vom Posteingang hierher: genau diese Automation aufklappen.
  // svelte-ignore state_referenced_locally
  let opened = $state<string | null>(inbox.take(project, ["automation"])?.record ?? null);
  $effect(() => {
    if (!opened) return;
    inbox.show({ place: "automation", project, record: opened });
    return () => inbox.show(null);
  });

  async function load() {
    try {
      overview = await automationsApi.list(project);
      suggestion = await automationsApi.suggestion(project);
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    load();
    invoke<HarnessInfo[]>("harnesses")
      .then((all) => (harnesses = all))
      .catch((err) => (error = String(err)));
    const unlisten = automationsApi.onChanged(load);
    // „Vor 5 Minuten“ und der nächste Termin sollen nicht stehen bleiben.
    const timer = setInterval(load, 60_000);
    return () => {
      clearInterval(timer);
      unlisten.then((stop) => stop()).catch(() => {});
    };
  });

  async function act(id: string, work: () => Promise<unknown>) {
    busy = id;
    error = null;
    notice = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
      await load();
    }
  }

  function trial(a: Automation) {
    opened = a.id;
    return act(a.id, () => automationsApi.trial(project, a.id));
  }

  async function saved(id: string) {
    const fresh = !editing?.automation;
    const answered = editing?.suggestion;
    editing = null;
    describing = false;
    error = null;
    if (answered) await automationsApi.settle(answered).catch((err) => (error = String(err)));
    await load();
    opened = id;
    notice = fresh ? t("automations.saved") : null;
  }

  function ready(start: Partial<Form>, understood: boolean) {
    describing = false;
    editing = { automation: null, start, understood };
  }

  function review() {
    inbox.target = { place: "parallel", project, record: null };
    onNavigate("Sitzungen");
  }

  const spent = (a: Automation) => spentLine(a.used.usd, { input: a.used.tokens, output: 0 });
</script>

<header class="top">
  <h1>{t("nav.automations")}</h1>
  {#if !editing && !describing && overview?.automations.length}
    <button class="primary" onclick={() => (describing = true)}>{t("automations.new")}</button>
  {/if}
</header>
<p class="muted">{t("automations.intro")}</p>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}
{#if overview?.paused}<div class="notice warn" role="status">{t("automations.paused")}</div>{/if}
<BudgetHint {project} />

{#if editing}
  {#key editing}
    <AutomationForm {project} {harnesses} all={overview?.automations ?? []} automation={editing.automation} start={editing.start} understood={editing.understood} onSaved={saved} onCancel={() => (editing = null)} />
  {/key}
{:else if suggestion && !describing}
  {@const found = suggestion}
  <section class="card suggestion" aria-labelledby="automation-suggested">
    <h2 id="automation-suggested">{t("automations.suggested")}</h2>
    <p class="task">{found.task}</p>
    <p>{t("automations.suggestedDays", { days: found.days, when: triggerText(found.trigger) })}</p>
    <p class="muted">{t("automations.suggestedLocal")}</p>
    <div class="actions">
      <button class="primary" onclick={() => (editing = { automation: null, start: suggestedForm(found), understood: true, suggestion: found.id })}>{t("automations.suggestedTake")}</button>
      <button class="secondary" disabled={busy === found.id} onclick={() => act(found.id, () => automationsApi.settle(found.id))}>{t("automations.suggestedDecline")}</button>
    </div>
  </section>
{/if}

{#if !editing && overview && (describing || !overview.automations.length)}
  <AutomationWords {project} {harnesses} all={overview.automations} onReady={ready} onCancel={overview.automations.length ? () => (describing = false) : null} />
{/if}

{#if overview && !editing}
  {#each overview.automations as a (a.id)}
    {@const state = stateOf(a, overview.paused)}
    <section class="card automation" aria-label={a.name}>
      <div class="head">
        <label class="switch">
          <input type="checkbox" role="switch" checked={a.enabled} disabled={busy === a.id} aria-label={t("automations.enable", { name: a.name })} onchange={(e) => act(a.id, () => automationsApi.enable(a.id, e.currentTarget.checked))} />
          <span>
            <strong>{a.name}</strong>
            <span class="muted">{triggerText(a.trigger, overview.automations)}</span>
          </span>
        </label>
        <span class="ui-badge {stateTone[state]}">{t(`automations.state.${state}`)}</span>
      </div>
      <p class="task">{a.task}</p>
      {#if a.problem && a.enabled}
        <div class="notice warn"><Pointed text={said(a.problem)} /></div>
      {:else}
        <AccountNote harness={a.harness} project={a.project} />
      {/if}
      {#if a.resumes}
        <div class="notice warn waits">
          <span>{t("automations.resumes", { time: whenText(a.resumes) })}</span>
          <button class="secondary" aria-label={t("automations.skipName", { name: a.name })} disabled={busy === a.id} onclick={() => act(a.id, () => automationsApi.skip(a.id))}>{t("automations.skip")}</button>
        </div>
      {/if}
      <p class="muted facts">
        {#if a.next_run && !overview.paused}<span>{t("automations.next", { time: whenText(a.next_run) })}</span>{/if}
        <span>{t("automations.used", { runs: a.used.runs, max: a.limits.runs_per_day })}</span>
        {#if spent(a)}<span>{t("automations.usedMonth", { spent: spent(a) })}</span>{/if}
      </p>
      <div class="actions">
        {#if state === "running"}
          <button class="secondary" onclick={() => act(a.id, () => automationsApi.stop(a.id))}>{t("automations.stop")}</button>
        {:else}
          <button class="secondary" title={t("automations.trialHint")} disabled={busy === a.id} onclick={() => trial(a)}>{t("automations.trial")}</button>
          <button class="secondary" onclick={() => (editing = { automation: a, start: {}, understood: false })}>{t("automations.change")}</button>
          <button class="secondary" onclick={() => (removing = a)}>{t("automations.remove")}</button>
        {/if}
      </div>
      <details open={opened === a.id} ontoggle={(e) => { if (e.currentTarget.open) opened = a.id; else if (opened === a.id) opened = null; }}>
        <summary>{t("automations.runs")} ({a.runs.length})</summary>
        {#each a.runs as run, i (run.id)}
          <RunItem {run} open={i === 0} onReview={review} />
        {:else}
          <p class="muted">{t("automations.noRuns")}</p>
        {/each}
      </details>
    </section>
  {/each}
{/if}

<p class="muted foot">{t("automations.onlyOn")}{#if overview && !overview.background} <Pointed text={t("automations.closed")} />{/if}</p>

<Dialog open={removing !== null} label={t("automations.removeTitle")} onClose={() => (removing = null)}>
  <h2>{t("automations.removeTitle")}</h2>
  <p>{t("automations.removeText", { name: removing?.name ?? "" })}</p>
  <div class="actions">
    <button class="secondary" onclick={() => (removing = null)}>{t("automations.cancel")}</button>
    <button
      class="primary"
      onclick={() => {
        const id = removing?.id;
        removing = null;
        if (id) act(id, () => automationsApi.remove(id));
      }}
    >{t("automations.remove")}</button>
  </div>
</Dialog>

<style>
  .top h1 { margin-bottom: 8px; }
  h2 { margin: 0 0 8px; }
  .suggestion { margin-bottom: 16px; display: grid; gap: 10px; }
  .suggestion p, .suggestion h2 { margin: 0; }
  .automation { margin-bottom: 12px; display: grid; gap: 10px; }
  .automation .notice { margin: 0; }
  .waits { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 12px; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .switch { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; min-width: 0; }
  .switch > span { display: grid; gap: 2px; overflow-wrap: anywhere; }
  .task { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .facts { margin: 0; display: flex; flex-wrap: wrap; gap: 4px 16px; font-size: 13px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; }
  summary { cursor: pointer; font-weight: 500; margin-bottom: 6px; }
  .foot { margin-top: 20px; font-size: 13px; line-height: 1.5; }
</style>
