<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Lokales Modell in einem Schritt: Rechner ansehen, vorschlagen, laden, prüfen.
  import Dialog from "#lib/components/Dialog.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import {
    Remaining,
    adviceAgainst,
    blocked,
    bringsEngine,
    fitBadge,
    gigabytes,
    hardwareText,
    localModels,
    note,
    phases,
    serverName,
    type Offer,
    type Overview,
    type SetupStatus,
  } from "#lib/localModels";
  import { gradeBadge, stepKinds } from "#lib/modelCheck";
  import { harnessApis, harnessLabels, type ModelProfile } from "#lib/models";

  let {
    harnesses,
    profiles,
    onChanged,
    onUseServer,
  }: {
    harnesses: HarnessInfo[];
    profiles: ModelProfile[];
    /** Profile oder Zuordnungen haben sich geändert. */
    onChanged: () => Promise<void>;
    /** Einen schon laufenden Server ins Formular übernehmen. */
    onUseServer: (address: string, name: string) => void;
  } = $props();

  let overview = $state<Overview | null>(null);
  let status = $state<SetupStatus | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let looking = $state(false);
  let busy = $state(false);
  let stopping = $state(false);
  let showAll = $state(false);
  let picked = $state<string | null>(null);
  let agent = $state<HarnessKind | null>(null);
  let slowOk = $state(false);
  let removing = $state<Offer | null>(null);
  let minutes = $state<number | null>(null);
  let remaining = new Remaining();
  /** Phasen, die in diesem Durchgang vorkamen. */
  let seen = $state<string[]>([]);

  const agents = $derived(harnesses.filter((h) => h.installed && harnessApis[h.kind].length > 0));
  const chosenAgent = $derived(agents.find((a) => a.kind === agent)?.kind ?? agents[0]?.kind ?? null);
  const advice = $derived(overview ? adviceAgainst(overview) : null);
  const offer = $derived(
    overview?.offers.find((o) => o.id === picked) ?? overview?.offers.find((o) => o.id === overview?.recommended) ?? null,
  );
  const visible = $derived(showAll || !offer ? (overview?.offers ?? []) : [offer]);
  const canStart = $derived(
    !!offer && !!chosenAgent && !busy && blocked(offer) === null && (offer.fit !== "slow" || slowOk),
  );
  const oldOllama = $derived(overview?.uses ? undefined : overview?.servers.find((s) => s.server === "ollama"));
  // Was schon eingetragen ist, braucht keinen Hinweis mehr.
  const freeServers = $derived(
    (overview?.servers ?? []).filter(
      (s) => s.models.length > 0 && !profiles.some((p) => p.base_url.replace(/\/v1$/, "") === s.address),
    ),
  );

  const modelName = (id: string) => overview?.offers.find((o) => o.id === id)?.name ?? id;
  const agentName = (kind: HarnessKind) => harnessLabels.find((h) => h.kind === kind)?.label ?? kind;

  async function look() {
    looking = true;
    error = null;
    try {
      overview = await localModels.overview();
    } catch (err) {
      error = String(err);
    } finally {
      looking = false;
    }
  }

  function take(next: SetupStatus | null) {
    status = next;
    if (!next?.running) return;
    if (next.phase && !seen.includes(next.phase)) seen = [...seen, next.phase];
    if (next.total > 0) {
      remaining.add(next.done, Date.now());
      minutes = remaining.minutes(next.total);
    } else {
      minutes = null;
    }
  }

  $effect(() => {
    inbox.show({ place: "models", project: null, record: null });
    return () => inbox.show(null);
  });

  // Das Einrichten läuft weiter, wenn man den Bereich verlässt.
  $effect(() => {
    let gone = false;
    let timer: ReturnType<typeof setTimeout>;
    async function follow() {
      const before = status?.running ?? false;
      const next = await localModels.status().catch(() => status);
      if (gone) return;
      take(next);
      if (before && !next?.running) {
        stopping = false;
        await Promise.all([look(), onChanged()]);
      }
      if (!gone) timer = setTimeout(follow, 700);
    }
    look();
    follow();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });

  async function start() {
    if (!offer || !chosenAgent) return;
    busy = true;
    error = null;
    notice = null;
    seen = [];
    minutes = null;
    remaining = new Remaining();
    try {
      await localModels.setup(offer.id, chosenAgent, slowOk);
      take(await localModels.status());
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    notice = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      await look();
    }
  }

  function remove(target: Offer) {
    removing = null;
    run(async () => {
      await localModels.remove(target.id);
      status = null;
      notice = t("localModel.removed", { name: target.name });
      await onChanged();
    });
  }

  function stop() {
    stopping = true;
    localModels.stop().catch((err) => (error = String(err)));
  }

  const resultKey = $derived(
    !status?.outcome
      ? null
      : !status.outcome.assigned
        ? "localModel.doneBad"
        : status.outcome.grade === "good"
          ? "localModel.done"
          : "localModel.doneWeak",
  );
</script>

<section class="ui-card local" aria-labelledby="local-model-title">
  <div class="head">
    <h2 id="local-model-title">{t("localModel.title")}</h2>
    {#if overview && !status?.running}
      <button class="ui-btn" onclick={look} disabled={looking || busy}>{t("localModel.again")}</button>
    {/if}
  </div>
  <p class="ui-muted">{t("localModel.intro")}</p>

  {#if error}<p class="message ui-err" role="alert"><Pointed text={error} /></p>{/if}
  {#if notice}<p class="message ui-ok" role="status">{notice}</p>{/if}

  {#if status?.running}
    <div class="progress">
      <strong>{t("localModel.settingUp", { name: modelName(status.model) })}</strong>
      <ol aria-live="polite">
        {#each phases.filter((p) => seen.includes(p)) as phase (phase)}
          {const now = $derived(status.phase === phase)}
          <li class={{ now }}>
            <span class="mark" aria-hidden="true">{now ? "●" : "✓"}</span>
            <span>{t(`localModel.phase.${phase}`)}</span>
          </li>
        {/each}
      </ol>
      {#if status.total > 0}
        <progress max={status.total} value={status.done} aria-label={status.phase ? t(`localModel.phase.${status.phase}`) : undefined}></progress>
        <span class="ui-muted small">
          {t("localModel.progress", { done: gigabytes(status.done), total: gigabytes(status.total) })}{#if minutes !== null}
            · {t("localModel.minutes", { count: minutes })}{/if}
        </span>
      {:else if status.phase === "check"}
        <ul>
          {#each stepKinds as kind (kind)}
            {const step = $derived(status.steps.find((s) => s.kind === kind))}
            <li>
              <span>{t(`modelCheck.kind.${kind}`)}</span>
              {#if step}
                <span class="ui-badge {gradeBadge[step.grade]}">{t(`modelCheck.found.${step.finding}`)}</span>
              {:else}
                <span class="ui-muted">{t(status.checking === kind ? "modelCheck.checking" : "modelCheck.waiting")}</span>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <progress aria-label={status.phase ? t(`localModel.phase.${status.phase}`) : undefined}></progress>
      {/if}
      <p class="ui-muted small">{t("localModel.background")}</p>
      <div><button class="ui-btn" onclick={stop} disabled={stopping}>{t(stopping ? "localModel.stopping" : "localModel.stop")}</button></div>
    </div>
  {:else}
    {#if status?.outcome && resultKey}
      <div class="message {status.outcome.assigned ? (status.outcome.grade === 'good' ? 'ui-ok' : 'ui-warn') : 'ui-err'}" role="status">
        <p>{t(resultKey, { name: modelName(status.model), agent: agentName(status.harness) })}</p>
        {#if status.outcome.assigned}<p class="small">{t("localModel.undo")}</p>{/if}
      </div>
    {:else if status?.stopped}
      <p class="message ui-neutral" role="status">{t("localModel.stopped")}</p>
    {:else if status?.error}
      <p class="message ui-err" role="alert"><Pointed text={said(status.error)} /></p>
    {/if}

    {#if !overview}
      {#if looking}<p class="ui-muted" role="status">{t("localModel.looking")}</p>{/if}
    {:else}
      <p class="small">{t("localModel.yours", { text: hardwareText(overview) })}</p>

      {#if advice}
        <div class="message ui-warn">
          <strong>{t("localModel.advice")}</strong>
          <p>{advice}</p>
          <p>{t("localModel.instead")}</p>
        </div>
      {/if}

      {#if !advice || showAll}
        <fieldset disabled={busy}>
          <legend class="visually-hidden">{t("localModel.choose")}</legend>
          {#each visible as o (o.id)}
            {const problem = $derived(blocked(o))}
            <div class={["offer", { selected: offer?.id === o.id }]}>
              <label>
                <input
                  type="radio"
                  name="local-model"
                  value={o.id}
                  checked={offer?.id === o.id}
                  disabled={problem !== null}
                  onchange={() => {
                    picked = o.id;
                    slowOk = false;
                  }}
                />
                <span class="text">
                  <span class="line">
                    <strong>{o.name}</strong>
                    <span class="ui-muted small">{t("localModel.by", { maker: o.maker })}</span>
                    {#if o.id === overview.recommended}<span class="ui-badge ui-ok">{t("localModel.recommended")}</span>
                    {:else}<span class="ui-badge {fitBadge[o.fit]}">{t(`localModel.fit.${o.fit}`)}</span>{/if}
                    {#if o.installed}<span class="ui-badge ui-neutral">{t("localModel.installed")}</span>{/if}
                  </span>
                  <span class="small">{note(o)}</span>
                  {#if problem}<span class="small problem">{problem}</span>{/if}
                </span>
              </label>
              <div class="facts small">
                <span class="ui-muted">{o.download > 0 ? t("localModel.download", { size: gigabytes(o.download) }) : t("localModel.noDownload")}</span>
                <button class="link" onclick={() => localModels.open(o.id, false)}>{t("localModel.license", { name: o.license })}</button>
                {#if o.policy_url}
                  <button class="link" onclick={() => localModels.open(o.id, true)}>{t("localModel.policy")}</button>
                {/if}
                {#if o.installed}
                  <button class="link" onclick={() => (removing = o)}>{t("localModel.remove")}</button>
                {/if}
              </div>
            </div>
          {/each}
        </fieldset>
      {/if}
      {#if !showAll}
        <div><button class="link" onclick={() => (showAll = true)}>{t(advice ? "localModel.show" : "localModel.others")}</button></div>
      {/if}

      {#if offer && blocked(offer) === null}
        {#if offer.fit === "slow"}
          <label class="consent"><input type="checkbox" bind:checked={slowOk} /> {t("localModel.slowConsent")}</label>
        {/if}
        {#if agents.length === 0}
          <p class="message ui-warn">{t("localModel.noAgent")}</p>
        {:else}
          <label class="agent">
            {t("localModel.agent")}
            <select class="ui-input" value={chosenAgent} onchange={(e) => (agent = e.currentTarget.value as HarnessKind)}>
              {#each agents as a (a.kind)}<option value={a.kind}>{a.label}</option>{/each}
            </select>
          </label>
        {/if}
        {#if offer.download > 0}
          <p class="ui-muted small">
            {t("localModel.source")}
            {#if overview.uses}{t("localModel.usesYours")}
            {:else if bringsEngine(offer)}
              {oldOllama ? t("localModel.oldOllama", { version: oldOllama.version ?? "" }) : t("localModel.withEngine")}
            {/if}
          </p>
        {/if}
        <div>
          <button class="ui-btn primary" onclick={start} disabled={!canStart}>
            {offer.download > 0 ? t("localModel.start", { size: gigabytes(offer.download) }) : t("localModel.startLoaded")}
          </button>
        </div>
      {/if}

      {#if overview.used_space > 1e7 && !overview.offers.some((o) => o.installed)}
        <p class="small row">
          {t("localModel.partial", { size: gigabytes(overview.used_space) })}
          <button class="link" onclick={() => run(localModels.discard)} disabled={busy}>{t("localModel.discard")}</button>
        </p>
      {/if}
      {#each freeServers as s (s.address)}
        <p class="small row">
          {t("localModel.running", { name: serverName(s.server) })} ({t("localModel.runningModels", { count: s.models.length })})
          <button class="link" onclick={() => onUseServer(`${s.address}/v1`, serverName(s.server))}>{t("localModel.use")}</button>
        </p>
      {/each}
    {/if}
  {/if}
</section>

<Dialog open={removing !== null} label={t("localModel.removeTitle", { name: removing?.name ?? "" })} onClose={() => (removing = null)}>
  {#if removing}
    {const target = $derived(removing)}
    <h2 class="dialog-title">{t("localModel.removeTitle", { name: target.name })}</h2>
    <p>{t("localModel.removeText")}</p>
    <div class="row">
      <button class="ui-btn" onclick={() => (removing = null)}>{t("common.cancel")}</button>
      <button class="ui-btn danger" onclick={() => remove(target)}>{t("localModel.remove")}</button>
    </div>
  {/if}
</Dialog>

<style>
  .local { display: grid; gap: 14px; margin: 16px 0; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  h2 { margin: 0; }
  .dialog-title { margin: 0 0 8px; }
  p { margin: 0; max-width: 75ch; line-height: 1.5; }
  .small { font-size: 12.5px; line-height: 1.5; }
  .message { padding: 10px 14px; border-radius: 8px; display: grid; gap: 6px; }
  fieldset { border: 0; margin: 0; padding: 0; display: grid; gap: 8px; min-width: 0; }
  .offer { border: 1px solid var(--border); border-radius: 10px; padding: 12px 14px; display: grid; gap: 6px; }
  .offer.selected { border-color: var(--text); box-shadow: 0 0 0 1px var(--text); }
  .offer label { display: grid; grid-template-columns: auto 1fr; gap: 10px; align-items: start; cursor: pointer; }
  .offer input { margin: 4px 0 0; }
  .text { display: grid; gap: 4px; }
  .line, .facts, .row { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 12px; }
  .facts { padding-left: 26px; }
  .problem { color: var(--err-fg); }
  .link { font: inherit; background: none; border: 0; padding: 0; color: inherit; text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
  .link:disabled { opacity: 0.6; cursor: default; }
  .consent { display: flex; gap: 8px; align-items: center; }
  .agent { display: flex; flex-wrap: wrap; gap: 6px 12px; align-items: center; }
  .progress { display: grid; gap: 12px; }
  .progress ol, .progress ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 6px; }
  .progress ol li { display: flex; gap: 8px; color: var(--text-muted); }
  .progress ol li.now { color: var(--text); font-weight: 500; }
  .progress ul li { display: grid; grid-template-columns: 160px 1fr; }
  .progress ul .ui-badge { justify-self: start; white-space: normal; }
  .mark { width: 1em; text-align: center; }
  progress { width: 100%; max-width: 520px; height: 8px; accent-color: var(--primary-bg); }
</style>
