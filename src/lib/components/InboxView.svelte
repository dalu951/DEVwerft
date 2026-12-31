<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import AgentRequest from "#lib/components/AgentRequest.svelte";
  import InboxSettings from "#lib/components/InboxSettings.svelte";
  import WeekCard from "#lib/components/WeekCard.svelte";
  import type { Target } from "#lib/week";
  import { when } from "#lib/history";
  import { t, said } from "#lib/i18n/index.svelte";
  import { blocks, inbox, inboxApi, kindLabel, paused, reasonLabel, snoozeUntil, type InboxItem, type InboxKind } from "#lib/inbox.svelte";
  import type { Answer } from "#lib/harness";

  // Posteingang über alle Projekte (ADR-0062).
  let { onOpen, onGo }: { onOpen: (item: InboxItem) => Promise<void>; onGo: (target: Target) => Promise<void> } = $props();

  let error = $state<string | null>(null);
  let expanded = $state<string | null>(null);

  const groups = $derived(
    [
      { title: t("inbox.blocking"), items: inbox.open.filter(blocks) },
      { title: t("inbox.look"), items: inbox.open.filter((i) => !blocks(i)) },
    ].filter((g) => g.items.length > 0),
  );
  const done = $derived(inbox.open.filter((i) => i.kind === "done" && !paused(i)).map((i) => i.id));
  const tone: Record<InboxKind, string> = {
    question: "ui-warn",
    approval: "ui-warn",
    live: "ui-err",
    ci: "ui-err",
    review: "ui-neutral",
    paused: "ui-warn",
    done: "ui-ok",
    tip: "ui-neutral",
  };

  async function run(action: () => Promise<unknown>) {
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err).replace(/^Error: /, "");
    }
  }

  async function answer(item: InboxItem, value: Answer) {
    const request = item.ask?.request;
    if (!item.ask || (request?.kind !== "approval" && request?.kind !== "question")) return;
    await inboxApi.answer(item.ask.session, request.request_id, value);
  }
</script>

<header>
  <div>
    <h1>{t("inbox.title")}</h1>
    <p class="ui-muted intro">{t("inbox.intro")}</p>
  </div>
  {#if done.length > 1}
    <button class="ui-btn" onclick={() => run(() => inbox.dismiss(done))}>{t("inbox.allSeen")}</button>
  {/if}
</header>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

{#if inbox.week}
  <WeekCard week={inbox.week} waiting={inbox.open.length} onGo={(target) => run(() => onGo(target))} onRead={() => run(() => inbox.readWeek())} />
{/if}

{#if groups.length === 0}
  <section class="ui-card empty">
    <strong>{t("inbox.empty")}</strong>
    <p class="ui-muted">{t("inbox.emptyText")}</p>
  </section>
{/if}

{#each groups as group, i (group.title)}
  <h2 id={i === 0 ? "inbox-first" : undefined} tabindex="-1">{group.title}</h2>
  <ul>
    {#each group.items as item (item.id)}
      {@const request = item.ask?.request}
      <li class="ui-card">
        <div class="meta ui-muted">
          <span class="ui-badge {item.reason === 'failed' ? 'ui-err' : paused(item) ? 'ui-warn' : tone[item.kind]}">{paused(item) ? t("inbox.kind.paused") : kindLabel(item.kind)}</span>
          <span class="project">{item.project_name || t("inbox.allProjects")}</span>
          <span class="time">{when(item.at)}</span>
        </div>
        <strong>{reasonLabel(item.reason)}</strong>
        {#if item.subject}<p class="subject">{item.subject}</p>{/if}
        {#if item.detail}<p class="ui-muted detail"><Pointed text={said(item.detail)} /></p>{/if}
        {#if expanded === item.id && (request?.kind === "approval" || request?.kind === "question")}
          <AgentRequest
            {request}
            asker={item.project && item.record ? { project: item.project, harness: null, record: item.record, topic: item.subject } : null}
            onanswer={(value) => answer(item, value)}
          />
        {/if}
        <div class="actions">
          {#if item.ask && expanded !== item.id}
            <button class="ui-btn primary" onclick={() => (expanded = item.id)}>{t("inbox.answerHere")}</button>
          {/if}
          <button class="ui-btn" class:primary={!item.ask} onclick={() => run(() => onOpen(item))}>{t("inbox.open")}</button>
          {#if !blocks(item)}
            <button class="ui-btn" onclick={() => run(() => inbox.dismiss([item.id]))}>{t("inbox.done")}</button>
          {/if}
          <span class="snooze">
            <button class="quiet" onclick={() => run(() => inbox.snooze(item.id, snoozeUntil("hour")))}>{t("inbox.hour")}</button>
            <button class="quiet" onclick={() => run(() => inbox.snooze(item.id, snoozeUntil("tomorrow")))}>{t("inbox.tomorrow")}</button>
          </span>
        </div>
      </li>
    {/each}
  </ul>
{/each}

{#if inbox.later.length > 0}
  <h2>{t("inbox.later")}</h2>
  <ul>
    {#each inbox.later as item (item.id)}
      <li class="ui-card later">
        <div>
          <strong>{reasonLabel(item.reason)}</strong>
          <span class="ui-muted">{item.project_name || t("inbox.allProjects")} · {t("inbox.back", { time: when(item.until) })}</span>
        </div>
        <button class="ui-btn" onclick={() => run(() => inbox.snooze(item.id, null))}>{t("inbox.wake")}</button>
      </li>
    {/each}
  </ul>
{/if}

<InboxSettings />

<style>
  .intro { margin: -10px 0 0; }
  .empty { margin-top: 20px; }
  .empty p { margin: 6px 0 0; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 10px; }
  li { display: grid; gap: 8px; padding: 14px 16px; }
  .meta { display: flex; align-items: center; gap: 10px; font-size: 12.5px; }
  .project { font-weight: 500; color: var(--text); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .time { margin-left: auto; white-space: nowrap; }
  p { margin: 0; overflow-wrap: anywhere; line-height: 1.5; }
  .detail { font-size: 13px; }
  .actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-top: 4px; }
  .snooze { margin-left: auto; display: flex; gap: 14px; }
  .quiet { all: unset; cursor: pointer; color: var(--text-muted); font-size: 12.5px; }
  .quiet:hover { color: var(--text); text-decoration: underline; }
  .quiet:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .later { grid-template-columns: 1fr auto; align-items: center; }
  .later div { display: grid; gap: 2px; font-size: 13px; }
</style>
