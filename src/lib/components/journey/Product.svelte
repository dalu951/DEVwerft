<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import { AttachmentDraft } from "#lib/attachments.svelte";
  import Attachments from "#lib/components/Attachments.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import HoursField from "#lib/components/journey/HoursField.svelte";
  import TonightForm from "#lib/components/journey/TonightForm.svelte";
  import HelperField from "#lib/components/journey/HelperField.svelte";
  import CareCard from "#lib/components/journey/CareCard.svelte";
  import CopyCard from "#lib/components/journey/CopyCard.svelte";
  import CoverCard from "#lib/components/journey/CoverCard.svelte";
  import DataPanel from "#lib/components/journey/DataPanel.svelte";
  import OfferCard from "#lib/components/backup/OfferCard.svelte";
  import EffortCard from "#lib/components/journey/EffortCard.svelte";
  import OverhaulCard from "#lib/components/journey/OverhaulCard.svelte";
  import NeedCard from "#lib/components/journey/NeedCard.svelte";
  import LeakList from "#lib/components/care/LeakList.svelte";
  import KeysCard from "#lib/components/journey/KeysCard.svelte";
  import LazyView from "#lib/components/LazyView.svelte";
  import ThriftField from "#lib/components/journey/ThriftField.svelte";
  import TrialCard from "#lib/components/journey/TrialCard.svelte";
  import UsableCard from "#lib/components/journey/UsableCard.svelte";
  import FoundCard from "#lib/components/journey/FoundCard.svelte";
  import PictureCard from "#lib/components/journey/PictureCard.svelte";
  import ReportsCard from "#lib/components/journey/ReportsCard.svelte";
  import SavedStates from "#lib/components/journey/SavedStates.svelte";
  import TasteOffer from "#lib/components/journey/TasteOffer.svelte";
  import TravelDialog from "#lib/components/journey/TravelDialog.svelte";
  import ProtectionBadge from "#lib/components/ProtectionBadge.svelte";
  import PhoneCard from "#lib/components/publish/PhoneCard.svelte";
  import PublishCard from "#lib/components/publish/PublishCard.svelte";
  import LowSpace from "#lib/components/LowSpace.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { openInEditor } from "#lib/files.svelte";
  import type { HarnessKind } from "#lib/harness";
  import { ago } from "#lib/ideas";
  import { said, t } from "#lib/i18n/index.svelte";
  import {
    STATIONS,
    headline,
    journeyApi,
    logText,
    nowText,
    offersCover,
    progress,
    readyText,
    runningProduct,
    startScript,
    station,
    type JourneyState,
    type Savepoint,
    type Trip,
    waitingText,
  } from "#lib/journey";
  import { leaksApi, openLeaks, type Leaks } from "#lib/leaks";
  import { agentName, logins } from "#lib/logins";
  import { wishText } from "#lib/preview.svelte";
  import type { Section } from "#lib/projects.svelte";
  import { terminalApi } from "#lib/terminal";
  import { ensureTrusted } from "#lib/trust.svelte";

  let {
    view = $bindable(),
    path,
    onNavigate,
  }: {
    view: JourneyState | null;
    path: string;
    onNavigate: (section: Section | "Einrichtung" | "Modelle") => void;
  } = $props();

  let busy = $state(false);
  let pausing = $state(false);
  let opening = $state(false);
  let error = $state<string | null>(null);
  let hint = $state<string | null>(null);
  /** Das Produkt hat keine Seite, dann hilft die Anleitung. */
  let guide = $state(false);
  let wish = $state("");
  const attached = new AttachmentDraft();
  let back = $state<Savepoint | null>(null);
  let curious = $state(false);
  let stopping = $state(false);
  let changing = $state(false);
  /** Gerade wird eine Uhrzeit gewählt. */
  let night = $state(false);
  let sent = $state(false);
  let cares = $state(true);
  let agents = $state<HarnessKind[]>([]);
  let leaks = $state<Leaks | null>(null);
  /** Eben Abgehaktes bleibt sichtbar, damit es sich zurücknehmen lässt. */
  let leaked = $state(false);

  // Rust-Stand und Oberfläche teilen sich `view`; nach dem Beenden ist es leer.
  const j = $derived(view!.journey);
  const at = $derived(station(j.stage));
  const p = $derived(progress(view!.steps));
  const status = $derived(j.status);
  const working = $derived(status.state === "working" || view!.running);
  /** Ein ruhender Bau lässt sich für später vormerken. */
  const plannable = $derived(!working && at >= 1 && (status.state === "paused" || (status.state === "waiting" && status.reason === "tonight")));
  const others = $derived(agents.filter((kind) => kind !== j.harness));
  const waitingWishes = $derived([...j.wishes, ...j.inbox].map(wishText));
  const subline = $derived.by(() => {
    switch (status.state) {
      case "working":
        return j.cover ? t("journey.sub.cover", { agent: agentName(j.cover), own: agentName(j.harness) }) : t("journey.sub.working");
      case "idle":
        if (openLeaks(leaks).length) return t("leaks.sub");
        return readyText(j, cares);
      case "paused":
        return t("journey.sub.paused");
      case "waiting":
        return waitingText(status);
      default:
        return null;
    }
  });

  $effect(() => {
    if (!view?.running) pausing = false;
    if (!working) sent = false;
  });

  // Nach jeder Arbeit des Agenten gibt es neue Commits, die noch niemand durchsucht hat.
  $effect(() => {
    if (working) return;
    leaksApi
      .scan(path)
      .then((found) => {
        leaks = found;
        leaked ||= openLeaks(found).length > 0;
      })
      .catch((err) => (error = String(err)));
  });

  $effect(() => {
    logins
      .alone(j.harness, path)
      .then((alone) => (cares = !alone.barred))
      .catch(() => {});
  });

  $effect(() => {
    journeyApi
      .agents()
      .then((kinds) => (agents = kinds))
      .catch(() => {});
  });

  async function act(work: () => Promise<JourneyState | null>): Promise<boolean> {
    busy = true;
    error = null;
    try {
      const next = await work();
      if (next) view = next;
      return true;
    } catch (err) {
      error = String(err);
      return false;
    } finally {
      busy = false;
    }
  }

  async function pause() {
    pausing = true;
    if (!(await act(() => journeyApi.pause(path)))) pausing = false;
  }

  async function sendWish(event: SubmitEvent) {
    event.preventDefault();
    if (await act(() => journeyApi.wish(path, wish, attached.selection()))) {
      wish = "";
      attached.reset();
    }
  }

  /** Ein laufendes Produkt kennt nur die alten Schlüssel. Es endet, damit das nächste Öffnen die neuen nimmt. */
  async function changeKey(work: () => Promise<JourneyState | null>): Promise<boolean> {
    if (!(await act(work))) return false;
    try {
      const running = runningProduct(await terminalApi.list(path));
      if (running) {
        await terminalApi.close(running.id);
        hint = t("journey.keys.restarted");
      }
    } catch (err) {
      error = String(err);
    }
    return true;
  }

  /** Erst der Wunsch, dann weiter ohne Schlüssel. So wird er gleich umgesetzt. */
  async function replaceService(text: string): Promise<JourneyState | null> {
    const next = await journeyApi.wish(path, text);
    return status.state === "needs-you" && status.need === "keys" ? journeyApi.keysLater(path) : next;
  }

  async function restore(trip: Trip) {
    back = null;
    await act(() => journeyApi.restore(path, trip));
  }

  async function remove() {
    stopping = false;
    error = null;
    try {
      await journeyApi.remove(path);
      view = null;
    } catch (err) {
      error = String(err);
    }
  }

  /** Zeigt das Produkt, ohne dass jemand wissen muss, wie es gestartet wird. */
  async function openProduct() {
    opening = true;
    hint = null;
    guide = false;
    error = null;
    try {
      const running = runningProduct(await terminalApi.list(path));
      if (running?.url) return await terminalApi.openInBrowser(running.url);
      const script = startScript(await terminalApi.scripts(path));
      if (!running && !script) {
        if (!(await journeyApi.openPage(path))) guide = true;
        return;
      }
      if (!running && script) await terminalApi.open(path, script.id, 100, 30, () => {});
      for (let i = 0; i < 60; i++) {
        await new Promise((done) => setTimeout(done, 500));
        const now = runningProduct(await terminalApi.list(path));
        if (now?.url) return await terminalApi.openInBrowser(now.url);
        if (!now) break;
      }
      hint = t("journey.openSlow");
    } catch (err) {
      error = String(err);
    } finally {
      opening = false;
    }
  }
</script>

<section class="product">
  <ol class="stations" aria-label={t("journey.stations")}>
    {#each STATIONS as s, i (s)}
      <li class:done={i < at || status.state === "idle"} class:now={i === at && status.state !== "idle"} aria-current={i === at ? "step" : undefined}>
        <span class="dot" aria-hidden="true">{i < at || status.state === "idle" ? "✓" : i + 1}</span>{t(`journey.station.${s}`)}
      </li>
    {/each}
  </ol>

  <div class="head">
    <div>
      <h1>{headline(view!)}</h1>
      {#if subline}<p class="ui-muted sub">{subline}</p>{/if}
    </div>
    <div class="actions">
      <ProtectionBadge project={path} />
      {#if j.released || p.done > 0}
        <button class="ui-btn" class:primary={status.state === "idle"} onclick={openProduct} disabled={opening}>
          {t(opening ? "journey.opening" : "journey.open")}
        </button>
        <button class="ui-btn" onclick={() => ((changing = true), (hint = null), (guide = false))} disabled={working || busy}>{t("preview.start")}</button>
      {/if}
      {#if !working && status.state === "waiting"}
        <button class="ui-btn primary" onclick={() => act(() => journeyApi.resume(path))} disabled={busy || pausing}>{t(status.reason === "tonight" ? "journey.tonight.now" : "journey.resumeNow")}</button>
      {/if}
      {#if working || status.state === "waiting"}
        <button class="ui-btn" onclick={pause} disabled={busy || pausing}>{t(pausing ? "journey.pausing" : "journey.pause")}</button>
      {:else if status.state === "paused"}
        <button class="ui-btn primary" onclick={() => act(() => journeyApi.resume(path))} disabled={busy}>{t("journey.resume")}</button>
      {/if}
      {#if plannable}
        <button class="ui-btn" onclick={() => (night = !night)} disabled={busy} aria-expanded={night}>{t(status.state === "paused" ? "journey.tonight.later" : "journey.tonight.other")}</button>
      {/if}
    </div>
  </div>

  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  <LowSpace project={path} />
  {#if sent && working}<div class="notice info" role="status">{t("preview.sent")}</div>{/if}
  {#if hint}<div class="notice info" role="status"><Pointed text={hint} /></div>{/if}
  {#if guide}
    <div class="notice info guide" role="status">
      {t("journey.openHow")}
      <button class="ui-btn" onclick={() => openInEditor(path, "README.md")}>{t("journey.openGuide")}</button>
    </div>
  {/if}

  {#if plannable && night}
    <div class="ui-card">
      <TonightForm
        {busy}
        onPlan={async (time) => {
          if (await act(() => journeyApi.tonight(path, time))) night = false;
        }}
        onCancel={() => (night = false)}
      />
    </div>
  {/if}

  {#if view!.waits_for}<div class="notice info" role="status"><Pointed text={said(view!.waits_for)} /> {t("journey.waitsFor")}</div>{/if}

  {#if status.state === "needs-you"}
    {#if status.need === "confirm" && j.picture}
      <PictureCard
        picture={j.picture}
        taste={j.taste}
        onWithout={(id) => act(() => journeyApi.without(path, id))}
        {busy}
        harness={j.harness}
        existing={!!j.taken}
        effort={view!.effort}
        thrift={j.thrift}
        onThrift={(thrift) => act(() => journeyApi.thrift(path, thrift))}
        asker={{ project: path, harness: j.harness, topic: `${j.picture.title}: ${j.picture.summary}` }}
        onConfirm={(picture, limit, tonight) => act(() => journeyApi.confirm(path, picture, limit, tonight))}
        onRevise={(text, files) => act(() => journeyApi.revise(path, text, files))}
      />
    {:else if status.need !== "keys"}
      <NeedCard
        need={status}
        {busy}
        {path}
        harness={j.harness}
        {others}
        onRetry={(tip, ways, by) => act(() => journeyApi.retry(path, tip, ways, by))}
        onSkip={() => act(() => journeyApi.skip(path))}
        onContinue={() =>
          act(async () => {
            await ensureTrusted(path);
            return journeyApi.resume(path);
          })}
        onSetup={() => onNavigate("Einrichtung")}
        onModels={() => onNavigate("Modelle")}
        onKeep={() => act(() => journeyApi.keepLocal(path))}
        onTonight={(time) => act(() => journeyApi.tonight(path, time))}
      />
    {/if}
  {:else if !working && offersCover(j)}
    <CoverCard {path} blocked={j.helper ? (j.away?.[j.helper]?.reason ?? null) : null} preferred={j.helper ?? null} {busy} onCover={(kind) => act(() => journeyApi.helper(path, kind))} />
  {:else if working}
    <div class="ui-card now" aria-live="polite">
      <span class="pulse" aria-hidden="true"></span>
      <div class="grow">
        {#if view!.live.task}<strong>{view!.live.task.title}</strong>{/if}
        <span class:ui-muted={!!view!.live.task}>{nowText(view!)}</span>
      </div>
    </div>
  {/if}

  {#if j.overhaul && !view!.running && (status.state === "idle" || j.overhaul.wanted)}
    <OverhaulCard overhaul={j.overhaul} {busy} onAnswer={(yes) => act(() => journeyApi.overhaul(path, yes))} />
  {/if}
  {#if j.taken}<FoundCard found={j.taken} />{/if}
  {#if view!.keys.length || (status.state === "needs-you" && status.need === "keys")}
    <KeysCard
      keys={view!.keys}
      asks={status.state === "needs-you" && status.need === "keys"}
      {busy}
      onSet={(name, value) => changeKey(() => journeyApi.setKey(path, name, value))}
      onForget={(name) => changeKey(() => journeyApi.forgetKey(path, name))}
      onLater={() => act(() => journeyApi.keysLater(path))}
      onWish={(text) => act(() => replaceService(text))}
    />
  {/if}

  {#if leaks && leaked}
    <LeakList bind:leaks {path} product={{ keys: view!.keys.length > 0, busy: busy || at < 2, onWish: (text) => act(() => journeyApi.wish(path, text)) }} />
  {/if}

  {#if j.trial || status.state === "idle"}
    <TrialCard lacking={j.taken?.missing} report={j.trial} {path} ready={status.state === "idle" && !view!.running} onShow={() => act(() => journeyApi.show(path))} />
  {/if}
  {#if j.trial && !j.trial.unseen && j.trial.pictures.length}<UsableCard usability={j.trial.usability ?? null} ready={status.state === "idle" && !view!.running} />{/if}

  {#if j.care}<CareCard report={j.care} {cares} />{/if}

  {#if view!.steps.length}
    <div class="ui-card">
      <div class="bar-head"><h2>{t("journey.steps")}</h2><span class="ui-muted">{t("journey.progress", { done: p.done, total: p.total })}</span></div>
      <div class="bar" role="progressbar" aria-valuenow={p.percent} aria-valuemin="0" aria-valuemax="100" aria-label={t("journey.steps")}>
        <span style:width="{p.percent}%"></span>
      </div>
      <ul class="steps">
        {#each view!.steps as step (step.id)}
          {@const state = view!.live.task?.id === step.id ? "in_progress" : step.status}
          <li class="step-{state}">
            <span class="mark" aria-hidden="true">{state === "done" ? "✓" : state === "in_progress" ? "●" : state === "blocked" ? "!" : "○"}</span>
            <span class="grow">{step.title}</span>
            <span class="ui-muted small">{t(`journey.step.${state}`)}</span>
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  {#if view!.effort && at >= 1}
    <EffortCard effort={view!.effort} {busy} halted={status.state === "needs-you" && status.need === "budget"} onLimit={(limit) => act(() => journeyApi.limit(path, limit))} />
  {/if}

  {#if j.released && status.state === "idle"}<OfferCard />{/if}

  {#if j.released || p.done > 0}
    <PhoneCard {path} />
    <PublishCard {path} savepoints={j.savepoints} onWish={(text) => act(() => journeyApi.wish(path, text))} />
  {/if}

  {#if view!.has_records}
    <DataPanel {path} working={view!.running} onRestore={view!.has_copies && j.savepoints.length ? () => (back = j.savepoints[0]) : null} />
  {/if}

  {#if at >= 2 && status.state !== "needs-you"}<TasteOffer project={path} fresh={`${j.wishes.length} ${j.inbox.length} ${status.state}`} />{/if}
  {#if j.released || p.done > 0}<ReportsCard {path} onView={(next) => (view = next)} />{/if}

  {#if at >= 2}
    <form class="ui-card" onsubmit={sendWish}>
      <h2><label for="journey-wish">{t("journey.wish.title")}</label></h2>
      <div class="wish">
        <Attachments draft={attached} harness={j.harness}>
          <Dictate bind:value={wish}>
            <textarea id="journey-wish" rows="2" bind:value={wish} placeholder={t("journey.wish.placeholder")}></textarea>
          </Dictate>
        </Attachments>
        <button class="ui-btn primary" disabled={busy || attached.pending > 0 || !wish.trim()}>{t("journey.wish.send")}</button>
      </div>
      {#if waitingWishes.length}
        <ul class="wishes">
          {#each waitingWishes as w, i (i)}<li><span class="ui-badge ui-neutral">{t("journey.wish.waiting")}</span> <span class="wish-text">{w}</span></li>{/each}
        </ul>
      {/if}
    </form>
  {/if}

  {#if j.stage === "live" && status.state === "idle" && !view!.running && !waitingWishes.length}<CopyCard {path} name={j.name} />{/if}

  <div class="ui-card">
    <h2>{t("journey.log.title")}</h2>
    <ul class="history">
      {#each j.log.slice(0, 8) as entry, i (`${entry.at}-${j.log.length - i}`)}
        <li><span class="grow">{logText(entry)}</span><span class="ui-muted small">{ago(entry.at)}</span></li>
      {/each}
    </ul>
  </div>

  <details class="ui-card" bind:open={curious}>
    <summary>{t("journey.details")}</summary>
    {#if curious && j.savepoints.length}
      <SavedStates
        states={j.savepoints}
        {path}
        {busy}
        running={view!.running}
        hasCopies={view!.has_copies}
        onBack={(state) => (back = state)}
        onMark={(mark) => act(() => journeyApi.remember(path, mark))}
      />
    {/if}
    <dl>
      <dt>{t("journey.folder")}</dt><dd>{path}</dd>
      {#if j.idea}<dt>{t("journey.new.idea")}</dt><dd class="idea">{j.idea}</dd>{/if}
    </dl>
    <HelperField {others} value={j.helper ?? null} {busy} onChange={(helper) => act(() => journeyApi.helper(path, helper))} />
    <HoursField value={j.hours ?? null} {busy} onChange={(hours) => act(() => journeyApi.hours(path, hours))} />
    <ThriftField value={j.thrift ?? "thorough"} sparing={view!.effort?.sparing} {busy} onChange={(thrift) => act(() => journeyApi.thrift(path, thrift))} />
    <div class="end">
      <p class="ui-muted small">{t("journey.stopHint")}</p>
      <button class="ui-btn" onclick={() => (stopping = true)} disabled={busy || view!.running}>{t("journey.stop")}</button>
    </div>
  </details>
</section>

{#if changing}
  <LazyView name="PreviewEditor" load={() => import("#lib/components/journey/PreviewEditor.svelte").then((m) => m.default)}>
    {#snippet children(PreviewEditor)}
      <PreviewEditor
        {path}
        {working}
        onView={(next) => (view = next)}
        onClose={(wished) => {
          changing = false;
          sent = wished;
        }}
      />
    {/snippet}
  </LazyView>
{/if}

<TravelDialog {path} target={back} current={back !== null && back.commit === j.savepoints[0]?.commit} onGo={restore} onClose={() => (back = null)} />

<Dialog open={stopping} label={t("journey.stopAsk")} onClose={() => (stopping = false)}>
  <h2>{t("journey.stopAsk")}</h2>
  <p>{t("journey.stopHint")}</p>
  <div class="actions">
    <button class="ui-btn danger" onclick={remove}>{t("journey.stop")}</button>
    <button class="ui-btn" onclick={() => (stopping = false)}>{t("journey.cancel")}</button>
  </div>
</Dialog>

<style>
  .product { max-width: 780px; margin: 0 auto; display: flex; flex-direction: column; gap: 16px; }
  .stations { list-style: none; display: flex; gap: 6px; margin: 0 0 8px; padding: 0; }
  .stations li { flex: 1; display: flex; flex-direction: column; align-items: center; gap: 6px; font-size: 13px; color: var(--text-muted); position: relative; }
  .stations li + li::before { content: ""; position: absolute; top: 14px; right: calc(50% + 20px); width: calc(100% - 34px); height: 2px; background: var(--border); }
  .stations li.done + li::before { background: var(--ok-fg); }
  .dot { width: 28px; height: 28px; border-radius: 50%; display: grid; place-items: center; background: var(--neutral-bg); color: var(--neutral-fg); font-weight: 600; box-sizing: border-box; }
  .done .dot { background: var(--ok-bg); color: var(--ok-fg); }
  .now .dot { background: var(--primary-bg); color: var(--primary-fg); }
  .stations .now { color: var(--text); font-weight: 600; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 20px; }
  h1 { font-size: 26px; margin: 0; }
  h2 { font-size: 15px; margin: 0; }
  .sub { margin: 6px 0 0; line-height: 1.6; max-width: 520px; }
  .actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
  .notice { margin: 0; }
  .notice.info { background: var(--accent-soft); }
  .guide { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .ui-card.now { display: flex; align-items: center; gap: 16px; }
  .now .grow { display: flex; flex-direction: column; gap: 3px; }
  .grow { flex: 1; min-width: 0; }
  .pulse { width: 12px; height: 12px; border-radius: 50%; background: var(--accent); animation: pulse 1.6s infinite; }
  @keyframes pulse { 50% { opacity: 0.25; } }
  .bar-head { display: flex; justify-content: space-between; align-items: baseline; }
  .bar { height: 8px; border-radius: 999px; background: var(--neutral-bg); margin: 12px 0 14px; overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--ok-fg); border-radius: 999px; transition: width 0.4s; }
  .steps, .history, .wishes { list-style: none; margin: 0; padding: 0; }
  .steps li, .history li { display: flex; gap: 12px; align-items: center; padding: 7px 0; }
  .steps .mark { width: 16px; text-align: center; color: var(--text-subtle); }
  .steps .step-done .mark { color: var(--ok-fg); }
  .steps .step-in_progress { font-weight: 500; }
  .steps .step-in_progress .mark { color: var(--accent); }
  .steps .step-blocked .mark { color: var(--err-fg); font-weight: 700; }
  .small { font-size: 12px; white-space: nowrap; }
  p.small { white-space: normal; line-height: 1.5; }
  .history { margin-top: 8px; }
  .wish { display: flex; gap: 10px; align-items: flex-start; margin-top: 10px; }
  .wish-text { white-space: pre-line; }
  .wishes { margin-top: 12px; display: flex; flex-direction: column; gap: 8px; }
  summary { cursor: pointer; font-weight: 500; }
  dd { overflow-wrap: anywhere; }
  .idea { white-space: pre-wrap; }
  .end { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-top: 18px; }
  @media (max-width: 820px) { .head { flex-direction: column; } }
</style>
