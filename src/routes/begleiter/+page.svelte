<script lang="ts">
  import { t, said } from "#lib/i18n/index.svelte";
  import { onDestroy, untrack } from "svelte";
  import {
    companion,
    isMobile,
    notify,
    scanTicket,
    type Abilities,
    type FeedEvent,
    type PausedWork,
    type ProjectBrief,
    type RemoteStartKind,
    type SessionSummary,
    type Update,
  } from "#lib/companion";
  import { approvalTitle, toolLabel, type Answer } from "#lib/harness";
  import { PHASES, applyEvent, emptyView, type FlowEvent } from "#lib/flow";
  import { allOnline, caughtUp, dueNow, headlines, headlineText, missedResult, pauseOf, onlineText, productPauseText, settleRequests, type FlowState, type Headline, type Line, type Request } from "#lib/feed";
  import AboutView from "#lib/components/companion/AboutView.svelte";
  import BeginView from "#lib/components/companion/BeginView.svelte";
  import ConsentDialog from "#lib/components/companion/ConsentDialog.svelte";
  import AgentRequest from "#lib/components/AgentRequest.svelte";
  import { fromPhone } from "#lib/explain.svelte";
  import Conversation from "#lib/components/companion/Conversation.svelte";
  import ChangesView from "#lib/components/companion/ChangesView.svelte";
  import PauseCard from "#lib/components/companion/PauseCard.svelte";
  import PinsView from "#lib/components/companion/PinsView.svelte";
  import ProductView from "#lib/components/companion/ProductView.svelte";
  import PastSessions from "#lib/components/companion/PastSessions.svelte";
  import { RemoteProduct } from "#lib/afar.svelte";
  import { RemotePins } from "#lib/afarPins.svelte";
  import { checkedText } from "#lib/uptime";
  import { NewProduct } from "#lib/begin.svelte";
  import { consent } from "#lib/consent.svelte";
  import { rows, Talk } from "#lib/talk.svelte";

  let desktop = $state<string | null>(null);
  let loaded = $state(false);
  let connection = $state<"off" | "connecting" | "on">("off");
  let sessions = $state<SessionSummary[]>([]);
  let projects = $state<ProjectBrief[]>([]);
  /** Was an einer Nutzungsgrenze steht (ADR-0103). */
  let paused = $state<PausedWork[]>([]);
  /** Die Projekte, wie der Rechner sie in dieser Verbindung zuletzt nannte. */
  let told: ProjectBrief[] | null = null;
  let remoteControl = $state(false);
  /** Was der Rechner darüber hinaus freigibt (ADR-0078). */
  let abilities = $state<Abilities>({});
  let tab = $state<"sessions" | "projects">("sessions");
  let startProject = $state<string | null>(null);
  let startKind = $state<RemoteStartKind>("session");
  let startTask = $state("");
  let startHarness = $state("");
  let feeds = $state<Record<number, Line[]>>({});
  let flows = $state<Record<number, FlowState>>({});
  let open = $state<number | null>(null);
  /** Eine Unterhaltung aus dem Verlauf eines Projekts. */
  let past = $state<string | null>(null);
  let historyOf = $state<string | null>(null);
  /** Von selbst öffnet sich eine Sitzung nur einmal, nicht gegen „Zurück“. */
  let opened = false;
  const talk = new Talk(companion.ask);
  /** Das Projekt, dessen „Mein Produkt“ offen ist. */
  let productOf = $state<string | null>(null);
  /** Das Projekt, dessen Änderungen offen sind. */
  let changesOf = $state<string | null>(null);
  /** Das Projekt, dessen Pins offen sind (ADR-0144). */
  let pinsOf = $state<string | null>(null);
  const product = new RemoteProduct(companion.ask);
  const pins = new RemotePins(companion.ask);
  /** Eine Idee, die am Rechner ein neues Produkt wird (ADR-0126). */
  let draft = $state.raw(new NewProduct(companion.ask));
  let beginning = $state(false);
  /** Je Verbindung geht eine Idee ohne Antwort nur einmal von selbst noch einmal los. */
  let resent = false;
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let manual = $state(false);
  let ticket = $state("");
  let rejected = $state(false);
  let retryAttempt = 0;
  let confirmForget = $state(false);
  let confirmStopId = $state<number | null>(null);
  let fromCache = $state(false);
  /** Vorführung ohne Rechner (ADR-0094). */
  let demo = $state(false);
  let about = $state(false);
  let retry: ReturnType<typeof setTimeout> | undefined;

  const CACHE_KEY = "devwerft.companion.snapshot";

  function saveSnapshot() {
    if (demo) return;
    try {
      globalThis.localStorage?.setItem(
        CACHE_KEY,
        JSON.stringify({ sessions, projects, paused, remoteControl }),
      );
    } catch {
      // Speicher voll oder gesperrt: ignorieren.
    }
  }

  function loadSnapshot() {
    try {
      const raw = globalThis.localStorage?.getItem(CACHE_KEY);
      if (!raw) return;
      const snap = JSON.parse(raw) as {
        sessions?: SessionSummary[];
        projects?: ProjectBrief[];
        paused?: PausedWork[];
        remoteControl?: boolean;
      };
      if (Array.isArray(snap.sessions)) sessions = snap.sessions;
      if (Array.isArray(snap.projects)) projects = snap.projects;
      if (Array.isArray(snap.paused)) paused = snap.paused;
      if (typeof snap.remoteControl === "boolean") remoteControl = snap.remoteControl;
      fromCache = sessions.length > 0 || projects.length > 0;
    } catch {
      // Defekter Cache: ignorieren.
    }
  }

  function clearSnapshot() {
    try {
      globalThis.localStorage?.removeItem(CACHE_KEY);
    } catch {
      // Ignorieren.
    }
    fromCache = false;
  }

  const current = $derived(sessions.find((s) => s.id === open) ?? null);
  /** Diese Unterhaltung kommt ganz vom Rechner, statt nur mitzulaufen. */
  const talking = $derived(past ?? (abilities.history ? (current?.conversation ?? null) : null));
  $effect(() => {
    const id = talking;
    untrack(() => talk.open(id));
  });
  $effect(() => {
    const id = connection === "on" && abilities.product ? productOf : null;
    untrack(() => product.open(id));
  });
  $effect(() => {
    const id = connection === "on" && abilities.pins ? pinsOf : null;
    untrack(() => pins.open(id));
  });
  $effect(() => {
    if (connection !== "on" || !abilities.begin || !draft.sent || draft.busy) return;
    if (!resent) untrack(sendIdea);
  });
  /** Was in den Projekten auf den Menschen wartet, und ob sonst alles läuft. */
  const due = $derived(dueNow(projects));
  const fine = $derived(connection === "on" ? allOnline(projects) : null);
  /** Sitzungen mit offenen Rückfragen, für Hinweis und Liste. */
  const waiting = $derived(
    sessions.filter((s) => (feeds[s.id] ?? []).some((l) => l.type === "request" && l.answered === null)),
  );
  /** Die Pause der offenen Unterhaltung oder Sitzung. */
  const pause = $derived.by(() => {
    if (talking) return talk.view?.session == null ? (paused.find((p) => p.id === talking) ?? null) : null;
    return current && pauseOf(paused, current);
  });
  const resting = $derived(projects.filter((p) => !p.product_waits && p.product_resumes != null));

  /** Der Rechner meldet gleich den neuen Stand. Bis dahin tippt niemand zweimal. */
  function resumed(id: string) {
    paused = paused.filter((p) => p.id !== id);
    talk.touch();
    companion.refresh().catch(() => {});
  }
  const isWaiting = (id: number) => waiting.some((s) => s.id === id);

  function openSession(s: SessionSummary) {
    notice = null;
    open = s.id;
    // Der nächste Auftrag hat eine andere Nummer, die Unterhaltung bleibt.
    past = (abilities.history && s.conversation) || null;
  }

  function goBack() {
    notice = null;
    open = null;
    past = null;
    if ((productOf || pinsOf) && connection === "on") companion.projects().catch(() => {});
    productOf = null;
    changesOf = null;
    pinsOf = null;
    beginning = false;
  }

  function openHeadline({ id, about }: Headline) {
    tab = "projects";
    if (about === "pins") pinsOf = id;
    else productOf = id;
  }

  /** Schickt die Idee ab und zeigt dann das neue Produkt. */
  async function sendIdea() {
    resent = true;
    const { name } = draft;
    const id = await draft.send();
    if (!id) return;
    companion.projects().catch(() => {});
    // Wer inzwischen woanders liest, bleibt dort.
    if (!beginning) return void (notice = t("begin.arrived", { name }));
    goBack();
    tab = "projects";
    productOf = id;
  }

  async function guard(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err).replace(/^Error: /, "");
    } finally {
      busy = false;
    }
  }

  function taskOf(id: number): string {
    return sessions.find((s) => s.id === id)?.task ?? t("mobile.sessionFallback");
  }

  /** Verlauf einer Sitzung. Erst zuweisen, dann lesen: `??=` gibt sonst das
   *  rohe Array statt des reaktiven zurück, und der erste Eintrag ginge verloren. */
  function linesOf(id: number): Line[] {
    feeds[id] ??= [];
    return feeds[id];
  }

  function addRequest(id: number, event: Request, announce: boolean) {
    const lines = linesOf(id);
    if (lines.some((l) => l.type === "request" && l.event.request_id === event.request_id)) return;
    lines.push({ type: "request", event, answered: null });
    if (announce) {
      const title = event.kind === "approval" ? approvalTitle(event.tool) : t("mobile.question");
      const body = event.kind === "approval" ? event.detail || taskOf(id) : (event.questions[0]?.question ?? taskOf(id));
      notify(title, body);
    }
  }

  function pushFlow(id: number, event: FlowEvent) {
    flows[id] ??= { view: emptyView(), activity: null };
    const flow = flows[id];
    applyEvent(flow.view, event, toolLabel);
    if (event.kind === "activity") flow.activity = event.detail ? `${toolLabel(event.tool)} ${event.detail}` : toolLabel(event.tool);
    if (event.kind === "phase" && event.state === "running" && event.detail) flow.activity = event.detail;
    if (event.kind === "finished") {
      flow.activity = null;
      linesOf(id).push({ type: "result", success: event.success, summary: event.summary, url: event.pr_url });
      sessions = sessions.map((s) => (s.id === id ? { ...s, running: false } : s));
      notify(event.success ? t("mobile.featureDone") : t("mobile.featureStopped"), event.pr_url ?? event.summary ?? taskOf(id));
    }
  }

  function push(id: number, event: FeedEvent) {
    if (talking && sessions.find((s) => s.id === id)?.conversation === talking) talk.touch();
    if (event.kind === "flow") {
      pushFlow(id, event.event);
      if (!sessions.some((s) => s.id === id)) companion.refresh().catch(() => {});
      return;
    }
    const lines = linesOf(id);
    switch (event.kind) {
      case "text":
        lines.push({ type: "text", text: event.text });
        break;
      case "tool":
        lines.push({ type: "tool", label: toolLabel(event.name), detail: event.detail, failed: false });
        break;
      case "tool-failed": {
        const last = lines.findLast((l) => l.type === "tool");
        if (last && last.type === "tool") last.failed = true;
        break;
      }
      case "notice":
        lines.push({ type: "notice", text: event.message });
        break;
      case "approval":
      case "question":
        addRequest(id, event, true);
        break;
      case "answered": {
        const req = lines.find((l) => l.type === "request" && l.event.request_id === event.request_id);
        if (req && req.type === "request") req.answered = event.summary;
        break;
      }
      case "finished":
        for (const l of lines) if (l.type === "request" && l.answered === null) l.answered = t("req.obsolete");
        lines.push({ type: "result", success: event.success, summary: event.summary });
        sessions = sessions.map((s) => (s.id === id ? { ...s, running: false } : s));
        break;
    }
    if (lines.length > 200) lines.splice(0, lines.length - 200);
    if (!sessions.some((s) => s.id === id)) companion.refresh().catch(() => {});
  }

  function onUpdate(u: Update) {
    switch (u.kind) {
      case "connected":
        connection = "on";
        desktop = u.desktop;
        rejected = false;
        retryAttempt = 0;
        fromCache = false;
        told = null;
        resent = false;
        break;
      case "message":
        if (u.message.type === "status") {
          sessions = u.message.sessions;
          paused = u.message.paused ?? [];
          fromCache = false;
          // Rückfragen, die schon vor dem Verbinden offen waren.
          for (const s of sessions) {
            for (const e of s.open) if (e.kind === "approval" || e.kind === "question") addRequest(s.id, e, false);
            const flow = caughtUp(flows[s.id], s);
            if (flow) flows[s.id] = flow;
            const result = missedResult(feeds[s.id] ?? [], s);
            if (result) linesOf(s.id).push(result);
          }
          settleRequests(feeds, sessions);
          if (!opened && open === null && past === null && productOf === null && changesOf === null && pinsOf === null && !beginning) {
            open = (sessions.find((s) => s.open.length > 0) ?? sessions.find((s) => s.running))?.id ?? null;
          }
          opened = true;
          talk.touch();
          saveSnapshot();
        } else if (u.message.type === "projects") {
          for (const news of headlines(told, u.message.projects)) {
            if (news.id !== (news.about === "pins" ? pinsOf : productOf)) {
              notify(t(news.about === "pins" ? "mobile.pins" : "mobile.product"), headlineText(news));
            }
          }
          told = u.message.projects;
          projects = u.message.projects;
          // Während einer Entscheidung bringt deren Antwort den neuen Stand.
          if (productOf && !product.busy) product.refresh();
          if (pinsOf && !pins.busy) pins.refresh();
          remoteControl = u.message.remote_control;
          abilities = u.message.abilities ?? {};
          fromCache = false;
          saveSnapshot();
        } else if (u.message.type === "rejected") {
          rejected = true;
          clearTimeout(retry);
          error = u.message.reason;
        } else if (u.message.type === "action-result") {
          if (u.message.ok) {
            notice = t("mobile.actionDone", { message: u.message.message });
            error = null;
            companion.refresh().catch(() => {});
            companion.projects().catch(() => {});
            if (u.message.session !== null && startProject !== null) {
              startTask = "";
              startProject = null;
              tab = "sessions";
            }
          } else {
            error = u.message.message;
          }
        } else if (u.message.type === "event") {
          push(u.message.session, u.message.event);
        } else if (u.message.type === "error") {
          error = u.message.message;
        }
        break;
      case "disconnected":
        connection = "off";
        if (!rejected) scheduleRetry();
        break;
    }
  }

  async function answer(id: number, request: string, value: Answer) {
    await companion.answer(id, request, value);
  }

  const explainer = (session: number, request: string) =>
    abilities.explain ? fromPhone(companion.ask, { what: "explain-request", session, request }) : null;

  function switchTab(next: "sessions" | "projects") {
    tab = next;
    notice = null;
    if (next === "projects" && connection === "on") {
      companion.projects().catch(() => {});
    }
  }

  function startRemote(event: SubmitEvent, projectId: string) {
    event.preventDefault();
    const task = startTask.trim();
    if (!task) return;
    guard(async () => {
      notice = null;
      await companion.start(projectId, startKind, task, startHarness || null);
    });
  }

  function stopRemote(sessionId: number) {
    if (confirmStopId !== sessionId) {
      confirmStopId = sessionId;
      return;
    }
    confirmStopId = null;
    guard(async () => {
      notice = null;
      await companion.stop(sessionId);
    });
  }

  function scheduleRetry() {
    clearTimeout(retry);
    if (!desktop || rejected) return;
    const delay = Math.min(60_000, 5_000 * 2 ** retryAttempt);
    retryAttempt += 1;
    retry = setTimeout(() => connect(), delay);
  }

  function isRejectedMessage(msg: string): boolean {
    return /nicht gekoppelt|koppel das handy bitte neu|abgelehnt|rejected/i.test(msg);
  }

  async function connect() {
    if (connection !== "off" || !desktop) return;
    connection = "connecting";
    error = null;
    try {
      await companion.connect(onUpdate);
    } catch (err) {
      connection = "off";
      const msg = String(err).replace(/^Error: /, "");
      error = msg;
      if (isRejectedMessage(msg)) {
        rejected = true;
        clearTimeout(retry);
      } else {
        scheduleRetry();
      }
    }
  }

  function pair(text: string) {
    guard(async () => {
      const info = await companion.pair(text.trim());
      desktop = info.desktop;
      rejected = false;
      retryAttempt = 0;
      ticket = "";
      manual = false;
      await connect();
    });
  }

  function scan() {
    guard(async () => {
      const text = await scanTicket();
      if (text) pair(text);
    });
  }

  function forget() {
    if (!confirmForget) {
      confirmForget = true;
      return;
    }
    confirmForget = false;
    guard(async () => {
      clearTimeout(retry);
      await companion.forget();
      clearSnapshot();
      draft.clear();
      consent.revoke();
      reset();
    });
  }

  function reset() {
    desktop = null;
    connection = "off";
    rejected = false;
    retryAttempt = 0;
    sessions = [];
    projects = [];
    paused = [];
    remoteControl = false;
    feeds = {};
    flows = {};
    goBack();
    historyOf = null;
    tab = "sessions";
    confirmStopId = null;
    abilities = {};
    opened = false;
    startProject = null;
    notice = null;
    error = null;
  }

  function startDemo() {
    guard(async () => {
      await companion.rehearse(true);
      draft = new NewProduct(companion.ask, false);
      demo = true;
      desktop = t("demo.desktop");
      await connect();
    });
  }

  function endDemo() {
    guard(async () => {
      await companion.disconnect();
      await companion.rehearse(false);
      about = false;
      reset();
      draft = new NewProduct(companion.ask);
      demo = false;
    });
  }

  guard(async () => {
    desktop = (await companion.info()).desktop;
    if (desktop) loadSnapshot();
    loaded = true;
    if (desktop) await connect();
  });

  onDestroy(() => {
    clearTimeout(retry);
    product.open(null);
    pins.open(null);
    companion.disconnect().catch(() => {});
  });
</script>

{#snippet pauseCard(work: PausedWork, named = false)}
  <PauseCard pause={work} {named} online={connection === "on"} canResume={abilities["follow-up"] === true} onresumed={resumed} />
{/snippet}

<div class="phone">
  <header class="top">
    <img src="/favicon.svg" alt="" width="22" height="22" />
    <span class="title">DEVwerft</span>
    {#if desktop}
      <span class={["dot", { on: connection === "on", wait: connection === "connecting" }]}></span>
    {/if}
  </header>

  {#if demo}
    <div class="demo" role="note">
      <span>{t("demo.banner")}</span>
      <button class="secondary" onclick={endDemo} disabled={busy}>{t("demo.end")}</button>
    </div>
  {/if}

  {#if error}<div class="notice error" role="alert">{error}</div>{/if}
  {#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

  {#if !loaded}
    <p class="muted center">{t("common.loading")}</p>
  {:else if about}
    <AboutView onBack={() => (about = false)} />
  {:else if !desktop}
    <section class="pair">
      <div class="frame" aria-hidden="true"><span></span><span></span><span></span><span></span></div>
      <h1>{t("mobile.pairTitle")}</h1>
      <p class="muted">
        {t("mobile.pairText")}
      </p>
      {#if isMobile()}
        <button class="big primary" onclick={scan} disabled={busy}>{t("mobile.scan")}</button>
      {/if}
      {#if manual || !isMobile()}
        <textarea rows="4" placeholder="DEVWERFT1:…" bind:value={ticket} aria-label={t("mobile.pairingText")}></textarea>
        <button class="big primary" onclick={() => pair(ticket)} disabled={busy || !ticket.trim()}>
          {busy ? t("mobile.pairing") : t("mobile.pair")}
        </button>
      {:else}
        <button class="big ghost" onclick={() => (manual = true)}>{t("mobile.paste")}</button>
      {/if}
      <button class="big ghost" onclick={startDemo} disabled={busy}>{t("demo.try")}</button>
      <p class="muted small">{t("mobile.privacy")}</p>
      <button class="link" onclick={() => (about = true)}>{t("about.open")}</button>
    </section>
  {:else if beginning}
    <section>
      <div class="detail-bar"><button class="back" onclick={goBack}>{t("mobile.backProjects")}</button></div>
      <BeginView {draft} online={connection === "on"} allowed={abilities.begin === true} onsend={sendIdea} />
    </section>
  {:else if productOf}
    <section>
      <div class="detail-bar"><button class="back" onclick={goBack}>{t("mobile.backProjects")}</button></div>
      {#if connection !== "on"}
        <p class="muted small">{t("mobile.connecting")}</p>
      {:else if !abilities.product}
        <p class="muted small">{t("mobile.productOff")}</p>
      {:else}
        <ProductView {product} online={connection === "on"} canDecide={abilities.decide === true} canExplain={abilities.explain === true} />
      {/if}
    </section>
  {:else if pinsOf}
    <section>
      <div class="detail-bar"><button class="back" onclick={goBack}>{t("mobile.backProjects")}</button></div>
      {#if connection !== "on"}
        <p class="muted small">{t("mobile.connecting")}</p>
      {:else if !abilities.pins}
        <p class="muted small">{t("mobile.pinsOff")}</p>
      {:else}
        <PinsView {pins} name={projects.find((p) => p.id === pinsOf)?.name ?? ""} online={connection === "on"} canSteer={abilities.steer === true} />
      {/if}
    </section>
  {:else if changesOf}
    <section>
      <div class="detail-bar"><button class="back" onclick={goBack}>{t("mobile.backProjects")}</button></div>
      <h1>{projects.find((p) => p.id === changesOf)?.name ?? t("mobile.changes")}</h1>
      {#if connection !== "on"}
        <p class="muted small">{t("mobile.connecting")}</p>
      {:else if !abilities.changes}
        <p class="muted small">{t("mobile.changesOff")}</p>
      {:else}
        <ChangesView project={changesOf} />
      {/if}
    </section>
  {:else if talking}
    <section>
      <div class="detail-bar">
        <button class="back" onclick={goBack}>{t("mobile.back")}</button>
        {#if talk.view?.session && remoteControl}
          {const running = $derived(talk.view.session)}
          <button class="secondary stop-btn" onclick={() => stopRemote(running)} disabled={busy}>
            {confirmStopId === running ? t("mobile.confirmStop") : t("mobile.stopBtn")}
          </button>
        {/if}
      </div>
      <Conversation {talk} online={connection === "on"} canWrite={abilities["follow-up"]} onAnswer={answer} {explainer}>
        {#if pause}{@render pauseCard(pause)}{/if}
      </Conversation>
    </section>
  {:else if current}
    <section>
      <div class="detail-bar">
        <button class="back" onclick={goBack}>{t("mobile.back")}</button>
        {#if current.running && remoteControl}
          <button class="secondary stop-btn" onclick={() => stopRemote(current.id)} disabled={busy}>
            {confirmStopId === current.id ? t("mobile.confirmStop") : t("mobile.stopBtn")}
          </button>
        {/if}
      </div>
      <h1 class="task">{current.task}</h1>
      <p class="muted small">
        {current.flow ? t("mobile.flowPrefix") : ""}{current.running ? (isWaiting(current.id) ? t("mobile.waitsForYou") : t("mobile.runningOn", { desktop: desktop ?? "" })) : t("mobile.ended")}
      </p>
      {#if current.flow}
        {const flow = $derived(flows[current.id])}
        <ol class="phases">
          {#each PHASES as p (p.id)}
            {const st = $derived(flow?.view[p.id].state ?? "waiting")}
            <li class="phase {st}">
              <span class="pdot" aria-hidden="true">{st === "done" ? "✓" : st === "failed" ? "✕" : ""}</span>
              <span>
                <strong>{p.title}</strong>
                {#if st === "running" && flow?.activity}<span class="muted small">{flow.activity}</span>{/if}
                {#if st === "running" && (flow?.view[p.id].round ?? 1) > 1}<span class="muted small">{t("mobile.round", { round: flow?.view[p.id].round ?? 1 })}</span>{/if}
              </span>
            </li>
          {/each}
        </ol>
        {#if !flow && current.running}
          <p class="muted small">{t("mobile.nextSteps")}</p>
        {/if}
      {/if}
      <ol class="feed">
        {#each feeds[current.id] ?? [] as line, i (i)}
          {#if line.type === "tool"}
            <li class={["step", { failed: line.failed }]}>
              <span class="icon">{line.failed ? "✕" : "✓"}</span>
              <span><strong>{line.label}</strong> <span class="muted">{line.detail}</span></span>
            </li>
          {:else if line.type === "text"}
            <li class="text">{line.text}</li>
          {:else if line.type === "notice"}
            <li class="muted small">{said(line.text)}</li>
          {:else if line.type === "request"}
            {const sessionId = $derived(current.id)}
            <li>
              <AgentRequest compact request={line.event} asker={explainer(sessionId, line.event.request_id)} answered={line.answered} onanswer={(a) => answer(sessionId, line.event.request_id, a)} />
            </li>
          {:else}
            <li class={["result", { failed: !line.success }]}>
              <strong>{line.success ? t("mobile.done") : current.flow ? t("mobile.stopped") : t("mobile.failed")}</strong>
              <span>{line.success ? line.summary : said(line.summary)}</span>
              {#if line.url}<span class="small">{t("mobile.pr", { url: line.url })}</span>{/if}
            </li>
          {/if}
        {:else}
          {#if !current.flow}
            <li class="muted small">
              {current.running ? t("mobile.waiting") : t("mobile.historyDesktop")}
              {#if abilities.history === false}{t("mobile.historyOff")}{/if}
            </li>
          {/if}
        {/each}
        {#if current.running && !isWaiting(current.id)}<li class="step live"><span class="icon spin"></span><span class="muted">{t("mobile.working")}</span></li>{/if}
      </ol>
      {#if pause}{@render pauseCard(pause)}{/if}
    </section>
  {:else}
    <section>
      <div class="desk card">
        <div>
          <strong>{desktop}</strong>
          <span class="muted small">
            {connection === "on" ? t("mobile.connected") : connection === "connecting" ? t("mobile.connecting") : t("mobile.unreachable")}
          </span>
        </div>
        {#if connection === "off"}
          <button class="secondary" onclick={connect}>{t("mobile.retry")}</button>
        {/if}
      </div>

      {#if waiting.length > 0}
        <button class="needs-you card" onclick={() => openSession(waiting[0])}>
          <span class="bell" aria-hidden="true">!</span>
          <span>
            <strong>{t("mobile.needsYou", { count: waiting.length })}</strong>
            <span class="muted small">{waiting[0].task}</span>
          </span>
          <span class="chev">›</span>
        </button>
      {/if}

      {#each due as item (`${item.about}-${item.id}`)}
        <button class="needs-you card" onclick={() => openHeadline(item)}>
          <span class="bell" aria-hidden="true">!</span>
          <span><strong>{headlineText(item)}</strong></span>
          <span class="chev">›</span>
        </button>
      {/each}
      {#if fine}
        <p class="fine card">{t("mobile.allOnline", { count: fine.count })} <span class="muted small">{checkedText(fine.checked)}</span></p>
      {/if}

      {#each paused as work (work.id)}{@render pauseCard(work, true)}{/each}
      {#each resting as p (p.id)}
        <button class="rests card" onclick={() => ((tab = "projects"), (productOf = p.id))}>
          <span>{productPauseText(p)}</span>
          <span class="chev">›</span>
        </button>
      {/each}

      {#if fromCache && connection !== "on"}
        <p class="muted small">{t("mobile.cachedHint")}</p>
      {/if}

      <div class="tabs" role="tablist">
        <button role="tab" aria-selected={tab === "sessions"} class={{ active: tab === "sessions" }} onclick={() => switchTab("sessions")}>
          {t("mobile.tabSessions")}
        </button>
        <button role="tab" aria-selected={tab === "projects"} class={{ active: tab === "projects" }} onclick={() => switchTab("projects")}>
          {t("mobile.tabProjects")}
        </button>
      </div>

      {#if tab === "sessions"}
        <h2>{t("mobile.sessions")}</h2>
        <ul class="sessions">
          {#each rows(sessions) as s (s.id)}
            <li>
              <button onclick={() => openSession(s)}>
                {#if isWaiting(s.id)}
                  <span class="state ask">{t("mobile.needsYouShort")}</span>
                {:else if pauseOf(paused, s)}
                  <span class="state">{t("mobile.paused")}</span>
                {:else}
                  <span class={["state", { running: s.running }]}>{s.running ? t("mobile.running") : t("mobile.finished")}</span>
                {/if}
                {#if s.flow}<span class="kind">{t("mobile.feature")}</span>{/if}
                <span class="label">{s.task}</span>
                <span class="chev">›</span>
              </button>
            </li>
          {:else}
            <li class="muted small empty-row">
              {connection === "on" ? t("mobile.idle") : t("mobile.waitDesktop")}
            </li>
          {/each}
        </ul>
      {:else}
        <h2>{t("mobile.projects")}</h2>
        {#if !remoteControl && connection === "on"}
          <p class="muted small">{t("mobile.remoteOff")}</p>
        {/if}
        <!-- Ältere Rechner nennen die Fähigkeit nicht. Dort steht hier nichts. -->
        {#if abilities.begin}
          <button class="big primary begin" onclick={() => (beginning = true)}>{t("begin.title")}</button>
        {:else if abilities.begin === false && remoteControl}
          <p class="muted small">{t("begin.off")}</p>
        {/if}
        <div class="project-list">
          {#each projects as p (p.id)}
            <article class="card project-card">
              <div class="project-head">
                <div>
                  <strong>{p.name}</strong>
                  <span class="muted small">
                    {#if p.branch}{`${p.branch} · `}{/if}{p.dirty > 0 ? t("mobile.projectDirty", { count: p.dirty }) : t("mobile.projectClean")}
                    {#if p.running > 0}{` · ${t("mobile.projectRunning", { count: p.running })}`}{/if}
                  </span>
                  {#if p.online}
                    <span class="small online {p.online.state}">
                      {onlineText(p.online)}
                      {#if p.online.checked_at}<span class="muted">{checkedText(p.online.checked_at)}</span>{/if}
                    </span>
                  {/if}
                </div>
                {#if p.product && abilities.product}
                  <button class="secondary" onclick={() => (productOf = p.id)}>{t("mobile.product")}</button>
                {/if}
                {#if p.pins && abilities.pins}
                  <button class="secondary" onclick={() => (pinsOf = p.id)}>{p.pins.open ? t("mobile.pinsOpen", { count: p.pins.open }) : t("mobile.pins")}</button>
                {/if}
                {#if abilities.changes}
                  <button class="secondary" onclick={() => (changesOf = p.id)}>{t("mobile.changes")}</button>
                {/if}
                {#if abilities.history}
                  <button
                    class="secondary"
                    aria-expanded={historyOf === p.id}
                    onclick={() => (historyOf = historyOf === p.id ? null : p.id)}
                  >
                    {t("mobile.history")}
                  </button>
                {/if}
                {#if remoteControl}
                  <button
                    class="secondary"
                    onclick={() => (startProject = startProject === p.id ? null : p.id)}
                    disabled={busy}
                  >
                    {t("mobile.startTitle")}
                  </button>
                {/if}
              </div>
              {#if remoteControl && startProject === p.id}
                <form class="start-form" onsubmit={(e) => startRemote(e, p.id)}>
                  <div class="start-row">
                    <select bind:value={startKind} aria-label={t("mobile.startTitle")}>
                      <option value="session">{t("mobile.startKindSession")}</option>
                      <option value="flow">{t("mobile.startKindFlow")}</option>
                    </select>
                    <select bind:value={startHarness} aria-label="Agent">
                      <option value="">{t("mobile.startAgentAuto")}</option>
                      <option value="claude">Claude Code</option>
                      <option value="codex">Codex</option>
                      <option value="gemini">Gemini CLI</option>
                      <option value="antigravity">Antigravity CLI</option>
                      <option value="opencode">OpenCode</option>
                      <option value="qwen">Qwen Code</option>
                      <option value="kimi">Kimi Code</option>
                    </select>
                  </div>
                  <textarea
                    rows="3"
                    bind:value={startTask}
                    placeholder={t("mobile.startTaskPlaceholder")}
                    disabled={busy}
                  ></textarea>
                  <div class="start-row">
                    <button type="submit" disabled={busy || !startTask.trim()}>{t("mobile.startBtn")}</button>
                    <button type="button" class="secondary" onclick={() => (startProject = null)}>{t("common.cancel")}</button>
                  </div>
                </form>
              {/if}
              {#if abilities.history && historyOf === p.id}
                <PastSessions project={p.id} onOpen={(id) => (past = id)} />
              {/if}
            </article>
          {:else}
            <p class="muted small empty-row">{t("mobile.noProjects")}</p>
          {/each}
        </div>
      {/if}

      <button class="link" onclick={() => (about = true)}>{t("about.open")}</button>
      {#if !demo}
        <button class="link danger" onclick={forget} disabled={busy}>
          {confirmForget ? t("mobile.confirmUnpair") : t("mobile.unpair")}
        </button>
      {/if}
    </section>
  {/if}
</div>

<ConsentDialog {demo} />

<style>
  :global(body) { background: #fafafa; }
  .phone { max-width: 520px; margin: 0 auto; padding: calc(env(safe-area-inset-top) + 12px) 20px calc(env(safe-area-inset-bottom) + 24px); min-height: 100vh; box-sizing: border-box; }
  /* Beim Scrollen bleibt der Inhalt unter Uhr und Akku verdeckt. */
  .phone::before { content: ""; position: fixed; inset: 0 0 auto; height: env(safe-area-inset-top); background: var(--bg); z-index: 5; }
  .top { display: flex; align-items: center; gap: 8px; padding: 8px 0 16px; }
  .demo { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 14px; padding: 10px 14px; border-radius: 12px; background: var(--warn-bg); color: var(--warn-fg); font-size: 13px; }
  .demo button { flex: none; }
  .title { font-weight: 600; font-size: 16px; flex: 1; }
  .dot { width: 10px; height: 10px; border-radius: 50%; background: #d4d4d8; }
  .dot.on { background: #16a34a; }
  .dot.wait { background: #eab308; }
  h1 { font-size: 22px; margin: 0 0 8px; }
  h2 { font-size: 13px; text-transform: uppercase; letter-spacing: .04em; color: #71717a; margin: 18px 0 8px; }
  .center { text-align: center; padding-top: 40vh; }
  .small { font-size: 12.5px; }
  .pair { display: grid; gap: 14px; text-align: center; padding-top: 24px; }
  .frame { position: relative; width: 140px; height: 140px; margin: 8px auto 16px; border-radius: 28px; background: #18181b; }
  .frame span { position: absolute; width: 28px; height: 28px; border-color: #fafafa; border-style: solid; }
  .frame span:nth-child(1) { top: 24px; left: 24px; border-width: 3px 0 0 3px; }
  .frame span:nth-child(2) { top: 24px; right: 24px; border-width: 3px 3px 0 0; }
  .frame span:nth-child(3) { bottom: 24px; left: 24px; border-width: 0 0 3px 3px; }
  .frame span:nth-child(4) { bottom: 24px; right: 24px; border-width: 0 3px 3px 0; }
  .big { width: 100%; padding: 14px; border-radius: 999px; font: inherit; font-weight: 600; font-size: 15px; cursor: pointer; }
  .big.ghost { background: transparent; border: 1px solid #e4e4e7; color: inherit; }
  .begin { margin-bottom: 14px; }
  textarea { font-family: ui-monospace, monospace; font-size: 12px; }
  .desk { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 16px; }
  .desk div { display: grid; gap: 2px; }
  .tabs { display: grid; grid-template-columns: 1fr 1fr; gap: 4px; margin-top: 16px; padding: 3px; border-radius: 10px; background: #f4f4f5; }
  .tabs button { all: unset; text-align: center; padding: 7px 10px; border-radius: 8px; font-size: 13.5px; font-weight: 500; cursor: pointer; color: #52525b; }
  .tabs button.active { background: #fff; color: #18181b; box-shadow: 0 1px 2px rgba(0, 0, 0, .06); }
  .project-list { display: grid; gap: 10px; }
  .project-card { display: grid; gap: 12px; padding: 14px 16px; }
  .project-head { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .project-head div { display: grid; gap: 2px; min-width: 0; flex: 1 1 150px; }
  .project-head button { white-space: nowrap; }
  .project-head .online { margin-top: 4px; }
  .online.good { color: var(--ok-fg); }
  .online.bad { color: var(--err-fg); font-weight: 600; }
  .fine { margin: 12px 0 0; padding: 12px 16px; font-size: 14px; line-height: 1.5; }
  .start-form { display: grid; gap: 8px; border-top: 1px solid #f4f4f5; padding-top: 10px; }
  .start-row { display: flex; gap: 8px; }
  .start-row select { flex: 1; }
  .detail-bar { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .stop-btn { color: #dc2626; }
  ul.sessions { list-style: none; margin: 0; padding: 0; background: #fff; border: 1px solid #e4e4e7; border-radius: 14px; overflow: hidden; }
  ul.sessions li + li { border-top: 1px solid #f4f4f5; }
  ul.sessions button { all: unset; box-sizing: border-box; width: 100%; display: flex; align-items: center; gap: 12px; padding: 14px 16px; cursor: pointer; }
  .label { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chev { color: #a1a1aa; font-size: 20px; }
  .state { font-size: 11px; font-weight: 600; padding: 2px 8px; border-radius: 999px; background: #f4f4f5; color: #52525b; }
  .state.running { background: #fef9c3; color: #854d0e; }
  .state.ask { background: #fef3c7; color: #92400e; }
  .kind { font-size: 11px; color: #71717a; border: 1px solid #e4e4e7; border-radius: 999px; padding: 1px 7px; }
  .empty-row { padding: 16px; }
  .needs-you { all: unset; box-sizing: border-box; width: 100%; display: flex; align-items: center; gap: 12px; margin-top: 12px; padding: 14px 16px; border-radius: 14px; background: #fffbeb; border: 1px solid #fcd34d; cursor: pointer; }
  .needs-you > span:nth-child(2) { flex: 1; display: grid; gap: 2px; min-width: 0; }
  .needs-you .small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .rests { all: unset; box-sizing: border-box; width: 100%; display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 12px; padding: 14px 16px; border: 1px solid var(--border); border-radius: 14px; background: var(--surface); font-weight: 600; cursor: pointer; }
  .needs-you:focus-visible, .rests:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .bell { width: 26px; height: 26px; flex: none; display: grid; place-items: center; border-radius: 50%; background: #f59e0b; color: #fff; font-weight: 700; }
  ol.phases { list-style: none; padding: 0; margin: 16px 0 0; display: grid; gap: 0; }
  .phase { display: flex; gap: 12px; align-items: flex-start; padding: 7px 0; font-size: 14px; color: #a1a1aa; }
  .phase > span:last-child { display: grid; gap: 2px; }
  .pdot { width: 20px; height: 20px; flex: none; display: grid; place-items: center; border-radius: 50%; border: 2px solid #e4e4e7; font-size: 11px; box-sizing: border-box; }
  .phase.running, .phase.done, .phase.failed { color: inherit; }
  .phase.running .pdot { border-color: #18181b; border-top-color: transparent; animation: spin 0.9s linear infinite; }
  .phase.done .pdot { background: #16a34a; border-color: #16a34a; color: #fff; }
  .phase.failed .pdot { background: #dc2626; border-color: #dc2626; color: #fff; }
  .phase.skipped { text-decoration: line-through; }
  .back { all: unset; color: #2563eb; cursor: pointer; padding: 4px 0 12px; display: inline-block; }
  .task { font-size: 19px; line-height: 1.35; }
  ol.feed { list-style: none; padding: 0; margin: 16px 0 0; display: grid; gap: 10px; }
  .step { display: flex; gap: 10px; align-items: baseline; font-size: 14px; }
  .step .icon { width: 18px; height: 18px; flex: none; display: grid; place-items: center; border-radius: 50%; background: #dcfce7; color: #166534; font-size: 11px; }
  .step.failed .icon { background: #fee2e2; color: #991b1b; }
  .step .muted { word-break: break-word; }
  .spin { border: 2px solid #e4e4e7; border-top-color: #18181b; background: transparent !important; animation: spin 0.9s linear infinite; box-sizing: border-box; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .text { white-space: pre-wrap; line-height: 1.5; }
  .result { display: grid; gap: 4px; padding: 12px 14px; border-radius: 12px; background: #dcfce7; color: #14532d; }
  .result.failed { background: #fee2e2; color: #7f1d1d; }
  .link { all: unset; display: block; margin: 32px auto 0; color: #71717a; cursor: pointer; font-size: 13px; }
  .link.danger { color: #dc2626; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) :global(body) { background: #09090b; }
    :global(:root:not([data-theme="light"])) .frame { background: #27272a; }
    :global(:root:not([data-theme="light"])) .big.ghost { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .tabs { background: #18181b; }
    :global(:root:not([data-theme="light"])) .tabs button { color: #a1a1aa; }
    :global(:root:not([data-theme="light"])) .tabs button.active { background: #27272a; color: #fafafa; }
    :global(:root:not([data-theme="light"])) .start-form { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) ul.sessions { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) ul.sessions li + li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .state { background: #27272a; color: #d4d4d8; }
    :global(:root:not([data-theme="light"])) .state.running { background: #422006; color: #fde68a; }
    :global(:root:not([data-theme="light"])) .spin { border-color: #3f3f46; border-top-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .result { background: #052e16; color: #bbf7d0; }
    :global(:root:not([data-theme="light"])) .result.failed { background: #450a0a; color: #fecaca; }
    :global(:root:not([data-theme="light"])) .state.ask { background: #422006; color: #fde68a; }
    :global(:root:not([data-theme="light"])) .kind { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .needs-you { background: #1c1408; border-color: #78350f; }
    :global(:root:not([data-theme="light"])) .pdot { border-color: #3f3f46; }
    :global(:root:not([data-theme="light"])) .phase.running .pdot { border-color: #fafafa; border-top-color: transparent; }
  }
  :global(:root[data-theme="dark"]) :global(body) { background: #09090b; }
  :global(:root[data-theme="dark"]) .frame { background: #27272a; }
  :global(:root[data-theme="dark"]) .big.ghost { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .tabs { background: #18181b; }
  :global(:root[data-theme="dark"]) .tabs button { color: #a1a1aa; }
  :global(:root[data-theme="dark"]) .tabs button.active { background: #27272a; color: #fafafa; }
  :global(:root[data-theme="dark"]) .start-form { border-color: #27272a; }
  :global(:root[data-theme="dark"]) ul.sessions { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) ul.sessions li + li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .state { background: #27272a; color: #d4d4d8; }
  :global(:root[data-theme="dark"]) .state.running { background: #422006; color: #fde68a; }
  :global(:root[data-theme="dark"]) .spin { border-color: #3f3f46; border-top-color: #fafafa; }
  :global(:root[data-theme="dark"]) .result { background: #052e16; color: #bbf7d0; }
  :global(:root[data-theme="dark"]) .result.failed { background: #450a0a; color: #fecaca; }
  :global(:root[data-theme="dark"]) .state.ask { background: #422006; color: #fde68a; }
  :global(:root[data-theme="dark"]) .kind { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .needs-you { background: #1c1408; border-color: #78350f; }
  :global(:root[data-theme="dark"]) .pdot { border-color: #3f3f46; }
  :global(:root[data-theme="dark"]) .phase.running .pdot { border-color: #fafafa; border-top-color: transparent; }
</style>
