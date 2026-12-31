<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Gespräche eines Pull Requests: lesen, selbst beantworten oder vom Agenten
  // abarbeiten lassen und danach freigeben (ADR-0088).
  import { onDestroy, untrack } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import { openInEditor } from "#lib/files.svelte";
  import { hooksConsent, toolLabel, type HarnessKind } from "#lib/harness";
  import CheckReasons from "#lib/components/CheckReasons.svelte";
  import { i18n, said, t } from "#lib/i18n/index.svelte";
  import { harnessLabels } from "#lib/models";
  import {
    approvals,
    diffLines,
    leaks,
    onTalks,
    place,
    prTalksApi,
    replies,
    suggested,
    type DiffLine,
    type Reply,
    type Talk,
    type TalksOverview,
  } from "#lib/prTalks";

  let { repo, number, startOpen = false }: { repo: string; number: number; startOpen?: boolean } = $props();

  const uid = $props.id();
  let open = $state(untrack(() => startOpen));
  let overview = $state<TalksOverview | null>(null);
  let picked = $state<string[]>([]);
  let harness = $state<HarnessKind>("claude");
  let edited = $state<Record<string, Reply>>({});
  let editedAt = 0;
  let activity = $state("");
  let answering = $state<string | null>(null);
  let answer = $state("");
  let diff = $state<{ lines: DiffLine[]; truncated: boolean } | null>(null);
  let discarding = $state(false);
  let busy = $state(false);
  let rerunning = $state(false);
  let error = $state<string | null>(null);
  let notes = $state<string[]>([]);

  const round = $derived(overview?.round ?? null);
  const openTalks = $derived(overview?.talks.filter((x) => x.open) ?? []);
  const doneTalks = $derived(overview?.talks.filter((x) => !x.open) ?? []);
  const outgoing = $derived(approvals(edited));
  const red = $derived(!!round?.checks.some((c) => c.outcome === "failed" || c.outcome === "timed-out"));

  async function load() {
    const fresh = await prTalksApi.load(repo, number);
    overview = fresh;
    picked = suggested(fresh);
    harness = fresh.harness;
    if (!fresh.running) activity = "";
    // Was der Mensch schon angepasst hat, bleibt beim Neuladen stehen.
    if (fresh.round && fresh.round.at !== editedAt) {
      editedAt = fresh.round.at;
      edited = replies(fresh.round);
      diff = null;
    }
  }

  async function run(action: () => Promise<unknown>) {
    busy = true;
    error = null;
    notes = [];
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  const unlisten = onTalks((progress) => {
    if (progress.repo !== repo || progress.number !== number || !open) return;
    if (progress.tool) activity = `${toolLabel(progress.tool)} ${progress.detail}`.trim();
    else load().catch((err) => (error = String(err)));
  });
  onDestroy(() => unlisten.then((stop) => stop()).catch(() => {}));

  function toggle() {
    open = !open;
    if (open && !overview) run(load);
  }

  function pick(id: string, on: boolean) {
    picked = on ? [...picked, id] : picked.filter((x) => x !== id);
  }

  const start = () =>
    run(async () => {
      await prTalksApi.start(repo, number, $state.snapshot(picked), harness, hooksConsent());
      await load();
    });

  const send = () =>
    run(async () => {
      try {
        const left = await prTalksApi.send(repo, number, outgoing);
        notes = [t("prTalks.allSent"), ...left.map(said)];
        editedAt = 0;
      } finally {
        // Auch nach einem Fehler: Ein Teil kann schon gesendet sein.
        await load();
      }
    });

  const discard = () =>
    run(async () => {
      discarding = false;
      await prTalksApi.discard(repo, number);
      await load();
    });

  const showDiff = () =>
    run(async () => {
      if (diff) {
        diff = null;
        return;
      }
      const raw = await prTalksApi.diff(repo, number);
      diff = { lines: diffLines(raw.text), truncated: raw.truncated };
    });

  function reply(talk: Talk, resolve: boolean) {
    const text = resolve ? "" : answer.trim();
    run(async () => {
      const note = await prTalksApi.answer(repo, number, { talk: talk.id, reply: text, resolve });
      answering = null;
      answer = "";
      notes = [note ? said(note) : t(resolve ? "prTalks.oneResolved" : "prTalks.oneSent")];
      await load();
    });
  }

  async function rerun() {
    const sha = overview?.sha;
    if (!sha) return;
    rerunning = true;
    await run(async () => {
      const count = await prTalksApi.rerunCi(repo, sha);
      notes = [t("prTalks.rerun.done", { count })];
      // Bis der Dienst den neuen Stand nennt, ist der Knopf erledigt.
      if (overview) overview.ci = null;
    });
    rerunning = false;
  }

  const where = (talk: Talk) => place(talk) ?? t("prTalks.general");
  const checkName = (name: string) => (name === "Secret-Scan" ? t("prTalks.check.secrets") : said(name));

  function when(date: string): string {
    const time = new Date(date);
    return Number.isNaN(time.getTime())
      ? ""
      : time.toLocaleString(i18n.locale, { dateStyle: "short", timeStyle: "short" });
  }

  if (untrack(() => startOpen)) run(load);
</script>

{#snippet head(talk: Talk)}
  <div class="where">
    {#if talk.spot && !talk.spot.old}
      <button class="link" onclick={() => openInEditor(repo, talk.spot!.path, talk.spot!.line ?? 1)} title={t("prTalks.openInEditor")}><code>{place(talk)}</code></button>
    {:else if talk.spot}
      <code>{place(talk)}</code><span class="muted small">{t("prTalks.before")}</span>
    {:else}
      <span class="muted small">{t("prTalks.general")}</span>
    {/if}
    {#if talk.outdated && !talk.resolved}<span class="ui-badge ui-neutral">{t("prTalks.outdated")}</span>{/if}
    {#if talk.url}<a class="small" href={talk.url} target="_blank" rel="noreferrer">{t("prTalks.online")}</a>{/if}
  </div>
{/snippet}

{#snippet comments(talk: Talk)}
  {#each talk.comments as comment, i (i)}
    <div class="comment">
      <p class="muted small by">{comment.mine ? t("prTalks.you") : comment.author}{when(comment.created_at) ? ` · ${when(comment.created_at)}` : ""}</p>
      <!-- Fremder Text: nur als Text, nie als HTML. -->
      <p class="body">{comment.body}</p>
    </div>
  {/each}
{/snippet}

<div class="talks">
  <button class="link toggle" onclick={toggle} aria-expanded={open} aria-controls="{uid}-panel" aria-label={t("prTalks.showLabel", { number })}>
    <span aria-hidden="true">{open ? "▾" : "▸"}</span> {t("prTalks.show")}
  </button>

  <div id="{uid}-panel" hidden={!open}>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    <div role="status">
      {#each notes as note, i (i)}<div class="notice ok">{note}</div>{/each}
    </div>

    {#if !overview}
      {#if busy}<p class="muted">{t("prTalks.loading")}</p>{/if}
    {:else}
      {#if overview.ci?.state === "failure"}
        <div class="bar">
          <span class="ui-badge ui-err">{t("prTalks.ciRed")}</span>
          {#if overview.can_rerun}
            <button class="secondary" onclick={rerun} disabled={busy}>{rerunning ? t("prTalks.rerunning") : t("prTalks.rerun")}</button>
          {/if}
        </div>
      {/if}

      {#if overview.running}
        <div class="bar box">
          <div class="grow">
            <strong>{t("prTalks.working")}</strong>
            <p class="muted small activity">{activity}</p>
          </div>
          <button class="secondary" onclick={() => run(() => prTalksApi.stop(repo, number))} disabled={busy}>{t("prTalks.stop")}</button>
        </div>
      {:else if round?.stage === "ready"}
        <section class="box" aria-labelledby="{uid}-ready">
          <h4 id="{uid}-ready">{t("prTalks.ready")}</h4>
          <p class="muted">{t("prTalks.readyHint")}</p>
          {#if round.summary}<p>{round.summary}</p>{/if}
          <HiddenNotes items={round.hidden} />

          {#if round.commit}
            <div class="bar">
              <span>{t("prTalks.files", { count: round.files.length })}</span>
              {#each round.checks as check (check.name)}
                <span class="small">{checkName(check.name)}: <span class="ui-badge {check.outcome === 'passed' ? 'ui-ok' : check.outcome === 'unavailable' ? 'ui-neutral' : 'ui-err'}">{t(`prTalks.check.${check.outcome}`)}</span></span>
              {/each}
              <button class="secondary" onclick={showDiff} aria-expanded={!!diff} disabled={busy}>{diff ? t("prTalks.diffHide") : t("prTalks.diff")}</button>
            </div>
            <CheckReasons checks={round.checks} />
            {#if round.pushed}<p class="muted small">{t("prTalks.pushed")}</p>{/if}
            {#if diff}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <pre class="diff" tabindex="0" aria-label={t("prTalks.diffLabel")}>{#each diff.lines as line, i (i)}<span class={line.kind}>{line.text}
</span>{/each}</pre>
              {#if diff.truncated}<p class="muted small">{t("prTalks.diffCut")}</p>{/if}
            {/if}
            {#if leaks(round)}
              <div class="notice error" role="alert">{t("prTalks.leaks")}</div>
            {:else if red}
              <div class="notice warn">{t("prTalks.red")}</div>
            {/if}
          {:else}
            <p class="muted">{t("prTalks.noChange")}</p>
          {/if}

          <ul class="list">
            {#each round.drafts as draft (draft.talk.id)}
              {@const mine = edited[draft.talk.id]}
              <li>
                {@render head(draft.talk)}
                {@render comments(draft.talk)}
                {#if draft.sent || !mine}
                  <p class="reply-sent">{draft.reply} <span class="ui-badge ui-ok">{t("prTalks.sent")}</span></p>
                {:else}
                  {#if !draft.reply}<p class="muted small">{t("prTalks.noDraft")}</p>{/if}
                  <textarea
                    class="ui-input"
                    rows="3"
                    aria-label={t("prTalks.draftLabel", { place: where(draft.talk) })}
                    bind:value={mine.text}
                    oninput={() => (mine.send = !!mine.text.trim())}
                  ></textarea>
                  <div class="bar">
                    <label class="check"><input type="checkbox" bind:checked={mine.send} /> {t("prTalks.sendThis")}</label>
                    {#if draft.talk.can_resolve}
                      <label class="check"><input type="checkbox" bind:checked={mine.resolve} disabled={!mine.send} /> {t("prTalks.resolve")}</label>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
          <div class="bar end">
            <span class="muted small grow">{round.commit && !round.pushed ? t("prTalks.approveHint", { branch: round.branch }) : t("prTalks.approveReplies")}</span>
            <button class="secondary" onclick={() => (discarding = true)} disabled={busy}>{t("prTalks.discard")}</button>
            <button class="primary" onclick={send} disabled={busy || leaks(round) || (!outgoing.length && !round.commit)}>{t("prTalks.approve")}</button>
          </div>
        </section>
      {:else}
        {#if round?.stage === "failed"}
          <div class="notice error bar" role="alert">
            <span class="grow"><strong>{t("prTalks.failed")}</strong><br />{said(round.summary)}</span>
            <button class="secondary" onclick={discard} disabled={busy}>{t("prTalks.dismiss")}</button>
          </div>
        {/if}
        {#if overview.truncated}<p class="muted small">{t("prTalks.truncated")}</p>{/if}
        {#if openTalks.length}
          <p class="muted">{t("prTalks.pick")}</p>
          <ul class="list">
            {#each openTalks as talk (talk.id)}
              <li class="pickable">
                <input
                  type="checkbox"
                  checked={picked.includes(talk.id)}
                  onchange={(e) => pick(talk.id, e.currentTarget.checked)}
                  aria-label={t("prTalks.pickOne", { place: where(talk) })}
                />
                <div class="grow">
                  {@render head(talk)}
                  {@render comments(talk)}
                  {#if answering === talk.id}
                    <textarea class="ui-input" rows="3" aria-label={t("prTalks.replyLabel")} bind:value={answer}></textarea>
                    <div class="bar">
                      <button class="primary" onclick={() => reply(talk, false)} disabled={busy || !answer.trim()}>{t("prTalks.replySend")}</button>
                      <button class="secondary" onclick={() => (answering = null)}>{t("prTalks.cancel")}</button>
                    </div>
                  {:else}
                    <div class="bar">
                      <button class="link small" onclick={() => ((answering = talk.id), (answer = ""))}>{t("prTalks.reply")}</button>
                      {#if talk.can_resolve}
                        <button class="link small" onclick={() => reply(talk, true)} disabled={busy}>{t("prTalks.resolve")}</button>
                      {/if}
                    </div>
                  {/if}
                </div>
              </li>
            {/each}
          </ul>
          <div class="bar end">
            {#if picked.length > overview.at_once}<span class="small warn-text">{t("prTalks.atMost", { count: overview.at_once })}</span>{/if}
            <label class="check">
              {t("prTalks.agent")}
              <select class="ui-input" bind:value={harness}>
                {#each harnessLabels as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
              </select>
            </label>
            <button class="primary" onclick={start} disabled={busy || !picked.length || picked.length > overview.at_once}>{t("prTalks.start", { count: picked.length })}</button>
          </div>
        {:else}
          <p class="muted">{t("prTalks.none")}</p>
        {/if}
        <div class="bar">
          <button class="link small" onclick={() => run(load)} disabled={busy}>{t("prTalks.reload")}</button>
        </div>
        {#if doneTalks.length}
          <details>
            <summary>{t("prTalks.done", { count: doneTalks.length })}</summary>
            <ul class="list">
              {#each doneTalks as talk (talk.id)}
                <li>
                  {@render head(talk)}
                  {@render comments(talk)}
                  <span class="ui-badge ui-ok">{talk.resolved ? t("prTalks.resolved") : t("prTalks.answered")}</span>
                </li>
              {/each}
            </ul>
          </details>
        {/if}
      {/if}
    {/if}
  </div>
</div>

<Dialog open={discarding} label={t("prTalks.discardTitle")} onClose={() => (discarding = false)}>
  <h3>{t("prTalks.discardTitle")}</h3>
  <p>{t("prTalks.discardText")}</p>
  <div class="bar end">
    <button class="secondary" onclick={() => (discarding = false)}>{t("prTalks.cancel")}</button>
    <button class="primary" onclick={discard}>{t("prTalks.discard")}</button>
  </div>
</Dialog>

<style>
  .talks { margin-top: 8px; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; font-size: 13px; }
  .link:hover { text-decoration: underline; }
  .link:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 4px; }
  .link:disabled { opacity: 0.6; cursor: default; }
  .small { font-size: 12.5px; }
  .grow { flex: 1; min-width: 0; }
  .toggle + div:not([hidden]) { margin-top: 10px; }
  .bar { display: flex; flex-wrap: wrap; gap: 8px 14px; align-items: center; margin: 8px 0; }
  .end { justify-content: flex-end; }
  .box { border: 1px solid var(--border); border-radius: 10px; padding: 12px 14px; margin: 8px 0; }
  .box h4 { margin: 0 0 4px; }
  .box p, .activity { margin: 4px 0; }
  .activity { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-height: 1.4em; }
  .list { list-style: none; margin: 10px 0; padding: 0; display: grid; gap: 14px; }
  .list li { border-top: 1px solid var(--border-subtle); padding-top: 12px; }
  .pickable { display: flex; gap: 10px; align-items: flex-start; }
  .where { display: flex; flex-wrap: wrap; gap: 4px 10px; align-items: center; }
  .where a { color: var(--accent); }
  .where code { font-size: 12.5px; overflow-wrap: anywhere; }
  .comment { margin: 6px 0; }
  .comment p { margin: 0; }
  .body { white-space: pre-wrap; overflow-wrap: anywhere; max-height: 320px; overflow: auto; }
  .reply-sent { white-space: pre-wrap; overflow-wrap: anywhere; }
  textarea { width: 100%; resize: vertical; margin-top: 4px; }
  .check { display: inline-flex; gap: 6px; align-items: center; font-size: 13px; }
  .check select { width: auto; padding: 5px 8px; }
  .warn-text { color: var(--warn-fg); }
  summary { cursor: pointer; font-size: 13px; color: var(--text-muted); }
  .diff { margin: 8px 0; padding: 8px 0; max-height: 420px; overflow: auto; border: 1px solid var(--border); border-radius: 8px; font-size: 12px; line-height: 1.5; }
  .diff span { display: block; padding: 0 10px; white-space: pre; width: max-content; min-width: 100%; box-sizing: border-box; }
  .diff .added { background: var(--ok-bg); color: var(--ok-fg); }
  .diff .removed { background: var(--err-bg); color: var(--err-fg); }
  .diff .hunk { color: var(--text-muted); }
  .diff .file { font-weight: 600; }
</style>
