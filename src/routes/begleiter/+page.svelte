<script lang="ts">
  import { onDestroy } from "svelte";
  import {
    companion,
    isMobile,
    notify,
    scanTicket,
    type FeedEvent,
    type SessionSummary,
    type Update,
  } from "$lib/companion";
  import { approvalTitle, toolLabel, type Answer, type SessionEvent } from "$lib/harness";
  import { PHASES, applyEvent, emptyView, type FlowEvent, type FlowView } from "$lib/flow";
  import AgentRequest from "$lib/components/AgentRequest.svelte";

  type Request = Extract<SessionEvent, { kind: "approval" } | { kind: "question" }>;
  type Line =
    | { type: "text"; text: string }
    | { type: "tool"; label: string; detail: string; failed: boolean }
    | { type: "notice"; text: string }
    | { type: "request"; event: Request; answered: string | null }
    | { type: "result"; success: boolean; summary: string; url?: string | null };

  /** Feature-Ablauf: sieben Schritte und das Ergebnis (ADR-0012). */
  interface FlowState {
    view: FlowView;
    activity: string | null;
  }

  let desktop = $state<string | null>(null);
  let loaded = $state(false);
  let connection = $state<"off" | "connecting" | "on">("off");
  let sessions = $state<SessionSummary[]>([]);
  let feeds = $state<Record<number, Line[]>>({});
  let flows = $state<Record<number, FlowState>>({});
  let open = $state<number | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let manual = $state(false);
  let ticket = $state("");
  let retry: ReturnType<typeof setTimeout> | undefined;

  const current = $derived(sessions.find((s) => s.id === open) ?? null);
  /** Sitzungen mit offenen Rückfragen, für Hinweis und Liste. */
  const waiting = $derived(
    sessions.filter((s) => (feeds[s.id] ?? []).some((l) => l.type === "request" && l.answered === null)),
  );
  const isWaiting = (id: number) => waiting.some((s) => s.id === id);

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
    return sessions.find((s) => s.id === id)?.task ?? "Sitzung";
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
      const title = event.kind === "approval" ? approvalTitle(event.tool) : "Der Agent hat eine Frage";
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
      notify(event.success ? "Feature fertig" : "Feature angehalten", event.pr_url ?? event.summary ?? taskOf(id));
    }
  }

  function push(id: number, event: FeedEvent) {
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
        for (const l of lines) if (l.type === "request" && l.answered === null) l.answered = "Nicht mehr nötig";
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
        break;
      case "message":
        if (u.message.type === "status") {
          sessions = u.message.sessions;
          // Rückfragen, die schon vor dem Verbinden offen waren.
          for (const s of sessions) {
            for (const e of s.open) if (e.kind === "approval" || e.kind === "question") addRequest(s.id, e, false);
          }
          open ??= (sessions.find((s) => s.open.length > 0) ?? sessions.find((s) => s.running))?.id ?? null;
        } else if (u.message.type === "event") {
          push(u.message.session, u.message.event);
        } else if (u.message.type === "error") {
          error = u.message.message;
        }
        break;
      case "disconnected":
        connection = "off";
        scheduleRetry();
        break;
    }
  }

  async function answer(id: number, request: string, value: Answer) {
    await companion.answer(id, request, value);
  }

  function scheduleRetry() {
    clearTimeout(retry);
    if (desktop) retry = setTimeout(() => connect(), 10_000);
  }

  async function connect() {
    if (connection !== "off" || !desktop) return;
    connection = "connecting";
    error = null;
    try {
      await companion.connect(onUpdate);
    } catch (err) {
      connection = "off";
      error = String(err).replace(/^Error: /, "");
      scheduleRetry();
    }
  }

  function pair(text: string) {
    guard(async () => {
      const info = await companion.pair(text.trim());
      desktop = info.desktop;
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
    guard(async () => {
      clearTimeout(retry);
      await companion.forget();
      desktop = null;
      connection = "off";
      sessions = [];
      feeds = {};
      flows = {};
      open = null;
    });
  }

  guard(async () => {
    desktop = (await companion.info()).desktop;
    loaded = true;
    if (desktop) await connect();
  });

  onDestroy(() => {
    clearTimeout(retry);
    companion.disconnect().catch(() => {});
  });
</script>

<div class="phone">
  <header class="top">
    <img src="/favicon.svg" alt="" width="22" height="22" />
    <span class="title">DEVwerft</span>
    {#if desktop}
      <span class="dot" class:on={connection === "on"} class:wait={connection === "connecting"}></span>
    {/if}
  </header>

  {#if error}<div class="notice error" role="alert">{error}</div>{/if}

  {#if !loaded}
    <p class="muted center">Lädt …</p>
  {:else if !desktop}
    <section class="pair">
      <div class="frame" aria-hidden="true"><span></span><span></span><span></span><span></span></div>
      <h1>Mit Desktop koppeln</h1>
      <p class="muted">
        Öffne auf deinem Rechner DEVwerft, gehe zu „Handy“ und tippe auf „Handy koppeln“. Dann scanne den QR-Code.
      </p>
      {#if isMobile()}
        <button class="big primary" onclick={scan} disabled={busy}>QR-Code scannen</button>
      {/if}
      {#if manual || !isMobile()}
        <textarea rows="4" placeholder="DEVWERFT1:…" bind:value={ticket} aria-label="Kopplungstext"></textarea>
        <button class="big primary" onclick={() => pair(ticket)} disabled={busy || !ticket.trim()}>
          {busy ? "Wird gekoppelt …" : "Koppeln"}
        </button>
      {:else}
        <button class="big ghost" onclick={() => (manual = true)}>Kopplungstext einfügen</button>
      {/if}
      <p class="muted small">Die Verbindung läuft verschlüsselt direkt zu deinem Rechner. Kein Konto, kein Server.</p>
    </section>
  {:else if current}
    <section>
      <button class="back" onclick={() => (open = null)}>‹ Sitzungen</button>
      <h1 class="task">{current.task}</h1>
      <p class="muted small">
        {current.flow ? "Feature-Ablauf · " : ""}{current.running ? (isWaiting(current.id) ? "Wartet auf dich" : "Läuft auf " + desktop) : "Beendet"}
      </p>
      {#if current.flow}
        {@const flow = flows[current.id]}
        <ol class="phases">
          {#each PHASES as p (p.id)}
            {@const st = flow?.view[p.id].state ?? "waiting"}
            <li class="phase {st}">
              <span class="pdot" aria-hidden="true">{st === "done" ? "✓" : st === "failed" ? "✕" : ""}</span>
              <span>
                <strong>{p.title}</strong>
                {#if st === "running" && flow?.activity}<span class="muted small">{flow.activity}</span>{/if}
                {#if st === "running" && (flow?.view[p.id].round ?? 1) > 1}<span class="muted small">Runde {flow?.view[p.id].round}</span>{/if}
              </span>
            </li>
          {/each}
        </ol>
        {#if !flow && current.running}
          <p class="muted small">Die nächsten Schritte erscheinen hier, sobald der Ablauf weiterkommt.</p>
        {/if}
      {/if}
      <ol class="feed">
        {#each feeds[current.id] ?? [] as line, i (i)}
          {#if line.type === "tool"}
            <li class="step" class:failed={line.failed}>
              <span class="icon">{line.failed ? "✕" : "✓"}</span>
              <span><strong>{line.label}</strong> <span class="muted">{line.detail}</span></span>
            </li>
          {:else if line.type === "text"}
            <li class="text">{line.text}</li>
          {:else if line.type === "notice"}
            <li class="muted small">{line.text}</li>
          {:else if line.type === "request"}
            {@const sessionId = current.id}
            <li>
              <AgentRequest compact request={line.event} answered={line.answered} onanswer={(a) => answer(sessionId, line.event.request_id, a)} />
            </li>
          {:else}
            <li class="result" class:failed={!line.success}>
              <strong>{line.success ? "Fertig" : current.flow ? "Angehalten" : "Fehlgeschlagen"}</strong>
              <span>{line.summary}</span>
              {#if line.url}<span class="small">Pull Request: {line.url}</span>{/if}
            </li>
          {/if}
        {:else}
          {#if !current.flow}
            <li class="muted small">
              {current.running ? "Warte auf die nächsten Schritte …" : "Der Verlauf dieser Sitzung liegt nur auf dem Desktop."}
            </li>
          {/if}
        {/each}
        {#if current.running && !isWaiting(current.id)}<li class="step live"><span class="icon spin"></span><span class="muted">arbeitet …</span></li>{/if}
      </ol>
    </section>
  {:else}
    <section>
      <div class="desk card">
        <div>
          <strong>{desktop}</strong>
          <span class="muted small">
            {connection === "on" ? "Verbunden" : connection === "connecting" ? "Verbindet …" : "Nicht erreichbar"}
          </span>
        </div>
        {#if connection === "off"}
          <button class="secondary" onclick={connect}>Erneut versuchen</button>
        {/if}
      </div>

      {#if waiting.length > 0}
        <button class="needs-you card" onclick={() => (open = waiting[0].id)}>
          <span class="bell" aria-hidden="true">!</span>
          <span>
            <strong>{waiting.length === 1 ? "Ein Agent braucht dich" : `${waiting.length} Agenten brauchen dich`}</strong>
            <span class="muted small">{waiting[0].task}</span>
          </span>
          <span class="chev">›</span>
        </button>
      {/if}

      <h2>Sitzungen</h2>
      <ul class="sessions">
        {#each sessions as s (s.id)}
          <li>
            <button onclick={() => (open = s.id)}>
              {#if isWaiting(s.id)}
                <span class="state ask">braucht dich</span>
              {:else}
                <span class="state" class:running={s.running}>{s.running ? "läuft" : "fertig"}</span>
              {/if}
              {#if s.flow}<span class="kind">Feature</span>{/if}
              <span class="label">{s.task}</span>
              <span class="chev">›</span>
            </button>
          </li>
        {:else}
          <li class="muted small empty-row">
            {connection === "on" ? "Gerade läuft nichts. Starte eine Sitzung auf dem Desktop." : "Sobald der Rechner erreichbar ist, erscheinen hier die Sitzungen."}
          </li>
        {/each}
      </ul>

      <button class="link danger" onclick={forget} disabled={busy}>Kopplung aufheben</button>
    </section>
  {/if}
</div>

<style>
  :global(body) { background: #fafafa; }
  .phone { max-width: 520px; margin: 0 auto; padding: calc(env(safe-area-inset-top) + 12px) 20px calc(env(safe-area-inset-bottom) + 24px); min-height: 100vh; box-sizing: border-box; }
  .top { display: flex; align-items: center; gap: 8px; padding: 8px 0 16px; }
  .title { font-weight: 600; font-size: 16px; flex: 1; }
  .dot { width: 10px; height: 10px; border-radius: 50%; background: #d4d4d8; }
  .dot.on { background: #16a34a; }
  .dot.wait { background: #eab308; }
  h1 { font-size: 22px; margin: 0 0 8px; }
  h2 { font-size: 13px; text-transform: uppercase; letter-spacing: .04em; color: #71717a; margin: 24px 0 8px; }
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
  textarea { font-family: ui-monospace, monospace; font-size: 12px; }
  .desk { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 16px; }
  .desk div { display: grid; gap: 2px; }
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
    :global(body) { background: #09090b; }
    .frame { background: #27272a; }
    .big.ghost { border-color: #27272a; }
    ul.sessions { background: #18181b; border-color: #27272a; }
    ul.sessions li + li { border-color: #27272a; }
    .state { background: #27272a; color: #d4d4d8; }
    .state.running { background: #422006; color: #fde68a; }
    .spin { border-color: #3f3f46; border-top-color: #fafafa; }
    .result { background: #052e16; color: #bbf7d0; }
    .result.failed { background: #450a0a; color: #fecaca; }
    .state.ask { background: #422006; color: #fde68a; }
    .kind { border-color: #27272a; }
    .needs-you { background: #1c1408; border-color: #78350f; }
    .pdot { border-color: #3f3f46; }
    .phase.running .pdot { border-color: #fafafa; border-top-color: transparent; }
  }
</style>
