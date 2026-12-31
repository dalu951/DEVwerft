<script lang="ts">
  // Projektleitung: links das Gespräch, rechts die Threads (ADR-0110).
  import { tick } from "svelte";
  import BudgetHint from "#lib/components/BudgetHint.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import LeadSettings from "#lib/components/lead/LeadSettings.svelte";
  import LowSpace from "#lib/components/LowSpace.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import ThreadCard from "#lib/components/lead/ThreadCard.svelte";
  import type { HarnessInfo } from "#lib/harness";
  import { said, t } from "#lib/i18n/index.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import { LEAD, count, doing, fitted, leadApi, rests, sorted, type Board, type Message, type Settings, type Thread } from "#lib/lead";
  import { parallelApi } from "#lib/parallel.svelte";
  import { invoke } from "#lib/tauri";
  import { usable } from "#lib/upgrade.svelte";

  let { project, onNavigate }: { project: string; onNavigate: (section: "Sitzungen") => void } = $props();

  let board = $state<Board | null>(null);
  let agents = $state<HarnessInfo[] | null>(null);
  let text = $state("");
  let error = $state<string | null>(null);
  let sending = $state(false);
  let busy = $state<number | null>(null);
  let stopping = $state<number[]>([]);
  let dropping = $state<Thread | null>(null);
  let clearing = $state(false);
  let log = $state<HTMLElement | null>(null);

  const settings = $derived(board && agents ? fitted(board.settings, agents) : null);
  const lists = $derived(sorted(board?.threads ?? []));
  const counts = $derived(count(board?.threads ?? []));
  const paused = $derived(lists.open.some((th) => th.state === "paused"));
  const active = $derived(!!board?.busy || lists.open.some((th) => th.state === "running" || th.state === "waiting" || rests(th)));

  // Kommt eine ältere Antwort später an, gilt sie nicht mehr.
  let asked = 0;
  async function load() {
    const mine = ++asked;
    try {
      const next = await leadApi.board(project);
      if (mine !== asked) return;
      const grew = next.talk.length !== board?.talk.length || next.busy !== board?.busy;
      board = next;
      stopping = stopping.filter((id) => (id === LEAD ? next.busy : next.threads.some((th) => th.id === id && th.state === "running")));
      if (grew) {
        await tick();
        log?.scrollTo({ top: log.scrollHeight });
      }
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    load();
    invoke<HarnessInfo[]>("harnesses")
      .then((all) => (agents = usable(all)))
      .catch((err) => (error = String(err)));
    const offs = [
      leadApi.onChanged(project, load),
      leadApi.onActivity(project, (id, tool, detail) => {
        const work = board?.at_work[id];
        if (work) Object.assign(work, { tool, detail });
      }),
    ];
    return () => offs.forEach((off) => void off.then((stop) => stop()).catch(() => {}));
  });

  // Wer hier zusieht, muss sein Ergebnis nicht noch einmal gemeldet bekommen.
  $effect(() => {
    inbox.show({ place: "lead", project, record: null });
    return () => inbox.show(null);
  });

  async function attempt(work: () => Promise<unknown>): Promise<boolean> {
    error = null;
    try {
      await work();
      return true;
    } catch (err) {
      error = String(err);
      return false;
    } finally {
      await load();
    }
  }

  async function act(id: number, work: () => Promise<unknown>) {
    busy = id;
    const done = await attempt(work);
    busy = null;
    return done;
  }

  async function send() {
    if (!text.trim() || sending || !settings?.harness) return;
    const chosen = $state.snapshot(settings) as Settings;
    sending = true;
    const sent = await attempt(async () => {
      if (board?.settings.harness !== chosen.harness) await leadApi.configure(project, chosen);
      await leadApi.say(project, text);
    });
    if (sent) text = "";
    sending = false;
  }

  function stop(id: number | null) {
    stopping = id === null ? [LEAD, ...lists.open.filter((th) => th.state === "running").map((th) => th.id)] : [...stopping, id];
    void attempt(() => leadApi.stop(project, id));
  }

  const secure = (thread: Thread) =>
    act(thread.id, async () => {
      await parallelApi.secure(project, { files: thread.unsaved, rewound: false });
      await leadApi.goOn(project, thread.id);
    });

  function drop(thread: Thread) {
    // Ohne Arbeitskopie geht nichts verloren.
    if (thread.place && dropping !== thread) {
      dropping = thread;
      return;
    }
    dropping = null;
    void act(thread.id, () => leadApi.drop(project, thread.id));
  }

  function look() {
    inbox.target = { place: "parallel", project, record: null };
    onNavigate("Sitzungen");
  }

  function jump(id: number) {
    const card = document.getElementById(`thread-${id}`);
    const folded = card?.closest<HTMLDetailsElement>("details.ended");
    if (folded) folded.open = true;
    card?.focus();
    card?.scrollIntoView({ block: "nearest" });
  }

  const known = (id: number) => board?.threads.find((th) => th.id === id);
  const words = (message: Message) => (message.from === "user" ? message.text : said(message.text));
</script>

<header class="top">
  <h1>{t("nav.lead")}</h1>
  {#if board?.talk.length || lists.ended.length}<button class="secondary" onclick={() => (clearing = true)} disabled={board?.busy}>{t("lead.clear")}</button>{/if}
</header>
<p class="muted">{t("lead.intro")}</p>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
<BudgetHint {project} />
<LowSpace {project} />
{#if agents && !agents.length}
  <div class="notice warn" role="status">{t("lead.noAgent")}</div>
{/if}
{#if settings?.harness && agents}
  <LeadSettings {project} {settings} {agents} onChange={(next) => void attempt(() => leadApi.configure(project, next))} />
{/if}

{#if board}
  <div class="columns">
    <section class="card talk" aria-label={t("lead.talk")}>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="log" role="log" aria-label={t("lead.talk")} tabindex="0" bind:this={log}>
        {#if !board.talk.length}
          <div class="start">
            <p><strong>{t("lead.empty")}</strong></p>
            <p class="muted">{t("lead.emptyText")}</p>
          </div>
        {/if}
        {#each board.talk as message, i (i)}
          <div class="message {message.from}">
            <span class="who">{t(`lead.from.${message.from}`)}</span>
            <div class="words">{words(message)}</div>
            {#if message.threads.length}
              <div class="made">
                <span class="muted">{t("lead.started", { count: message.threads.length })}</span>
                {#each message.threads as id (id)}
                  {@const thread = known(id)}
                  {#if thread}<button class="chip" onclick={() => jump(id)}>#{id} {thread.title}</button>{/if}
                {/each}
              </div>
            {/if}
          </div>
        {/each}
        {#if board.busy}
          {@const work = board.at_work[LEAD]}
          <div class="message lead" role="status">
            <span class="who">{t("lead.from.lead")}</span>
            <div class="muted">{work?.tool ? doing(work) : t("lead.thinking")}</div>
          </div>
          {#if board.call === "user"}<p class="muted next">{t("lead.next")}</p>{/if}
        {/if}
      </div>
      <form
        class="write"
        onsubmit={(e) => {
          e.preventDefault();
          void send();
        }}
      >
        <Dictate bind:value={text} disabled={sending}>
          <textarea
            rows="3"
            bind:value={text}
            disabled={sending}
            aria-label={t("lead.message")}
            placeholder={t("lead.message")}
            onkeydown={(e) => {
              if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey)) return;
              e.preventDefault();
              void send();
            }}
          ></textarea>
        </Dictate>
        <div class="row">
          <button class="primary" disabled={sending || !text.trim() || !settings?.harness}>{t("lead.send")}</button>
          {#if board.busy}<button type="button" class="secondary" disabled={stopping.includes(LEAD)} onclick={() => stop(LEAD)}>{t(stopping.includes(LEAD) ? "lead.stopping" : "lead.stop")}</button>{/if}
          <span class="muted hint">{t("lead.sendHint")}</span>
        </div>
      </form>
    </section>

    <section class="threads" aria-label={t("lead.threads")}>
      <div class="head">
        <h2>{t("lead.threads")}</h2>
        {#if board.threads.length}<span class="muted" role="status">{t("lead.count", counts)}</span>{/if}
        {#if paused}<button class="secondary" onclick={() => void attempt(() => leadApi.goOn(project))}>{t("lead.goOnAll")}</button>{/if}
        {#if active}<button class="secondary" onclick={() => stop(null)}>{t("lead.stopAll")}</button>{/if}
      </div>
      {#snippet card(thread: Thread)}
        <ThreadCard
          {thread}
          board={board!}
          busy={busy === thread.id}
          stopping={stopping.includes(thread.id)}
          onStop={() => stop(thread.id)}
          onGoOn={() => void act(thread.id, () => leadApi.goOn(project, thread.id))}
          onSecure={() => void secure(thread)}
          onLook={look}
          onDrop={() => drop(thread)}
          onNote={(note) => act(thread.id, () => leadApi.note(project, thread.id, note))}
        />
      {/snippet}
      {#if !board.threads.length}<p class="muted">{t("lead.noThreads")}</p>{/if}
      {#each lists.open as thread (thread.id)}{@render card(thread)}{/each}
      {#if lists.ended.length}
        <details class="ended" open={!lists.open.length}>
          <summary>{t("lead.over", { count: lists.ended.length })}</summary>
          <div class="stack">{#each lists.ended as thread (thread.id)}{@render card(thread)}{/each}</div>
        </details>
      {/if}
    </section>
  </div>
{/if}

{#if dropping}
  {@const thread = dropping}
  <Dialog open label={t("lead.dropTitle")} onClose={() => (dropping = null)}>
    <h2>{t("lead.dropTitle")}</h2>
    <p>{t("lead.dropText", { title: thread.title })}</p>
    <div class="buttons">
      <button class="secondary" onclick={() => (dropping = null)}>{t("lead.cancel")}</button>
      <button class="danger" onclick={() => drop(thread)}>{t("lead.drop")}</button>
    </div>
  </Dialog>
{/if}
{#if clearing}
  <Dialog open label={t("lead.clearTitle")} onClose={() => (clearing = false)}>
    <h2>{t("lead.clearTitle")}</h2>
    <p>{t("lead.clearText")}</p>
    <div class="buttons">
      <button class="secondary" onclick={() => (clearing = false)}>{t("lead.cancel")}</button>
      <button
        class="primary"
        onclick={() => {
          clearing = false;
          void attempt(() => leadApi.clear(project));
        }}>{t("lead.clear")}</button>
    </div>
  </Dialog>
{/if}

<style>
  .top { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .top h1 { margin: 0; }
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 16px; align-items: start; }
  @media (max-width: 1000px) { .columns { grid-template-columns: minmax(0, 1fr); } }
  .talk { padding: 0; display: flex; flex-direction: column; overflow: hidden; }
  .log { height: min(56vh, 620px); overflow: auto; padding: 16px; display: flex; flex-direction: column; gap: 14px; }
  .log:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .start { margin: auto; text-align: center; max-width: 380px; line-height: 1.5; }
  .message { display: grid; gap: 4px; justify-items: start; max-width: 92%; }
  .message.user { align-self: flex-end; justify-items: end; }
  .who { font-size: 12px; font-weight: 600; color: var(--text-muted); }
  .words { white-space: pre-wrap; overflow-wrap: anywhere; line-height: 1.5; }
  .user .words { background: var(--accent-soft); padding: 8px 12px; border-radius: 10px; }
  .app .words { background: var(--warn-bg); color: var(--warn-fg); padding: 8px 12px; border-radius: 10px; }
  .made { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; margin-top: 4px; font-size: 12.5px; }
  .chip { border: 1px solid var(--border); background: var(--surface); color: inherit; border-radius: 999px; padding: 3px 10px; font: inherit; cursor: pointer; text-align: left; }
  .chip:hover { background: var(--surface-hover); }
  .next { margin: 0; font-size: 13px; }
  .write { border-top: 1px solid var(--border); padding: 12px 16px; display: grid; gap: 8px; }
  .hint { font-size: 12px; }
  .threads { display: grid; gap: 10px; }
  .head { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; }
  .head h2 { margin: 0; }
  .head .muted { flex: 1; font-size: 13px; }
  .ended summary { cursor: pointer; color: var(--text-muted); padding: 4px 0; }
  .stack { display: grid; gap: 10px; margin-top: 6px; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
</style>
