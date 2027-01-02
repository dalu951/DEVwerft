<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { untrack } from "svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import { relativeTime, type CommitInfo } from "#lib/git";
  import {
    activityText,
    culprits,
    huntApi,
    outcomeText,
    verdictText,
    type HuntOptions,
    type HuntView,
  } from "#lib/hunt.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import { parseLines } from "#lib/parallel.svelte";

  // Geführte Suche nach dem Commit, der einen Fehler gebracht hat (ADR-0080).
  let {
    project,
    onShow,
    onTask,
  }: {
    project: string;
    onShow: (commit: CommitInfo) => void;
    /** Übergibt einen Auftrag an eine Sitzung. Fehlt ohne Zugang zu Sitzungen. */
    onTask?: (task: string) => void;
  } = $props();

  let open = $state(false);
  let view = $state<HuntView | null>(null);
  let options = $state<HuntOptions | null>(null);
  let error = $state<string | null>(null);
  let starting = $state(false);
  let stopping = $state(false);

  let description = $state("");
  let check = $state("");
  let message = $state("");
  let good = $state("");
  let setup = $state("");
  let carry = $state("");

  const outcome = $derived(view?.state.outcome ?? null);
  const result = $derived(outcome ? outcomeText(outcome) : null);
  const found = $derived(culprits(outcome));
  const carried = $derived(parseLines(carry));
  const offered = $derived((options?.changed ?? []).filter((path) => !carried.includes(path)));

  async function look() {
    view = await huntApi.view(project).catch(() => null);
    if (!view?.running) stopping = false;
    if (view) open = true;
  }

  $effect(() => {
    const path = project;
    untrack(look);
    const stop = huntApi.onChanged(path, () => void look());
    return () => void stop.then((off) => off()).catch(() => {});
  });

  async function show() {
    open = true;
    error = null;
    try {
      options = await huntApi.options(project);
      check ||= options.checks[0] ?? "";
      setup ||= options.setup;
      carry ||= options.carry.join("\n");
    } catch (err) {
      error = String(err);
    }
  }

  async function start() {
    starting = true;
    error = null;
    try {
      await huntApi.start(project, {
        check,
        setup,
        carry: carried,
        good: good.trim() || null,
        message: message.trim() || null,
        description,
      });
      await look();
    } catch (err) {
      error = String(err);
    } finally {
      starting = false;
    }
  }

  function stop() {
    stopping = true;
    void huntApi.stop(project);
  }

  /** Zurück zum Formular, mit den Angaben der letzten Suche. */
  async function again() {
    const last = view?.request;
    await huntApi.clear(project);
    view = null;
    if (last && !check) {
      ({ check, setup, description } = last);
      carry = last.carry.join("\n");
      good = last.good ?? "";
      message = last.message ?? "";
    }
    await show();
  }

  async function explain() {
    error = null;
    try {
      const brief = await huntApi.brief(project);
      if (brief) onTask?.(brief);
    } catch (err) {
      error = String(err);
    }
  }
</script>

{#if !open}
  <p class="opener"><button class="secondary" onclick={show}>{t("hunt.open")}</button></p>
{:else}
  <section class="card hunt" aria-label={t("hunt.title")}>
    <div class="head">
      <h3>{t("hunt.title")}</h3>
      {#if !view}<button class="secondary" onclick={() => (open = false)}>{t("hunt.close")}</button>{/if}
    </div>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

    {#if !view}
      <p class="muted">{t("hunt.intro")}</p>
      <div class="field">
        <label for="hunt-description">{t("hunt.description")}</label>
        <Dictate bind:value={description}>
          <textarea id="hunt-description" rows="2" placeholder={t("hunt.descriptionPlaceholder")} bind:value={description}></textarea>
        </Dictate>
      </div>
      <label class="field">
        <span>{t("hunt.check")}</span>
        <input class="code" type="text" spellcheck="false" placeholder="npm test" bind:value={check} />
        <small class="muted">{t("hunt.checkHint")}</small>
      </label>
      {#if options && options.checks.length > 1}
        <div class="chips">
          {#each options.checks as command (command)}
            <button class="chip" class:on={check === command} onclick={() => (check = command)}>{command}</button>
          {/each}
        </div>
      {/if}
      {#if onTask}
        <p class="muted">
          {t("hunt.noTest")}
          <button class="link" disabled={!description.trim()} onclick={() => onTask(t("hunt.testBrief", { description: description.trim() }))}>{t("hunt.askTest")}</button>
        </p>
      {/if}
      <details>
        <summary>{t("hunt.more")}</summary>
        <label class="field">
          <span>{t("hunt.carry")}</span>
          <textarea class="code" rows="2" spellcheck="false" bind:value={carry}></textarea>
          <small class="muted">{t("hunt.carryHint")}</small>
        </label>
        {#if offered.length}
          <div class="chips">
            {#each offered as path (path)}
              <button class="chip" aria-label={t("hunt.add", { path })} onclick={() => (carry = [...carried, path].join("\n"))}>+ {path}</button>
            {/each}
          </div>
        {/if}
        <label class="field">
          <span>{t("hunt.message")}</span>
          <input class="code" type="text" spellcheck="false" bind:value={message} />
          <small class="muted">{t("hunt.messageHint")}</small>
        </label>
        <label class="field">
          <span>{t("hunt.goodState")}</span>
          <input class="code" type="text" spellcheck="false" list="hunt-tags" placeholder={t("hunt.goodAuto")} bind:value={good} />
          <small class="muted">{t("hunt.goodHint")}</small>
        </label>
        <datalist id="hunt-tags">
          {#each options?.tags ?? [] as tag (tag)}<option value={tag}></option>{/each}
        </datalist>
        <label class="field">
          <span>{t("hunt.setup")}</span>
          <textarea class="code" rows="2" spellcheck="false" placeholder="npm ci" bind:value={setup}></textarea>
          <small class="muted">{t("hunt.setupHint")}</small>
        </label>
      </details>
      {#if options}
        <p class={options.level === "limited" ? "notice warn" : "muted"}>
          {t(options.level === "limited" ? "hunt.safeLimited" : "hunt.safe")}
        </p>
      {/if}
      <p><button class="primary" onclick={start} disabled={starting || !check.trim()}>{t("hunt.start")}</button></p>
    {:else}
      {#if view.error}<div class="notice error" role="alert"><Pointed text={said(view.error)} /></div>{/if}
      {#if view.running}
        <div class="now" role="status">
          <span class="spinner" aria-hidden="true"></span>
          <div class="grow">
            <strong>{view.state.activity ? activityText(view.state.activity) : t("hunt.starting")}</strong>
            {#if view.state.current}<span class="muted">{view.state.current.id.slice(0, 7)} · {view.state.current.summary}</span>{/if}
            {#if view.state.left}<span class="muted">{t("hunt.left", { count: view.state.left })}</span>{/if}
          </div>
          <button class="secondary" onclick={stop} disabled={stopping}>{stopping ? t("hunt.stopping") : t("hunt.stop")}</button>
        </div>
      {:else if result}
        <div class="notice {result.tone}" role="status">
          <strong>{result.title}</strong><br />{result.text}
        </div>
      {/if}

      {#if found.length}
        <ul class="log">
          {#each found as commit (commit.id)}
            <li>
              <span class="sha">{commit.id.slice(0, 7)}</span>
              <span class="summary">{commit.summary}</span>
              <span class="meta">{commit.author} · {relativeTime(commit.time)}</span>
              <button class="secondary" onclick={() => onShow(commit)}>{t("hunt.show")}</button>
            </li>
          {/each}
        </ul>
      {/if}
      {#if !view.running}
        <div class="buttons">
          {#if found.length && onTask}<button class="primary" onclick={explain}>{t("hunt.explain")}</button>{/if}
          <button class="secondary" onclick={again}>{t("hunt.again")}</button>
        </div>
      {/if}

      {#if view.state.steps.length}
        <h4>{t("hunt.steps")}</h4>
        <ul class="log steps">
          {#each view.state.steps as step, i (i)}
            <li>
              <span class="sha">{step.commit.id.slice(0, 7)}</span>
              <span class="summary">{step.commit.summary}</span>
              <span class="verdict {step.verdict}">{verdictText(step)}</span>
              {#if step.output}
                <details class="output"><summary>{t("hunt.output")}</summary><pre>{step.output}</pre></details>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .opener { margin: 0 0 12px; }
  .hunt { display: flex; flex-direction: column; gap: 12px; margin-bottom: 16px; }
  .hunt p, .hunt h3, .hunt h4 { margin: 0; }
  .hunt h3 { font-size: 15px; }
  .hunt h4 { font-size: 13px; }
  .hunt .notice { margin: 0; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .field textarea { width: 100%; box-sizing: border-box; min-height: 0; }
  .code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  small { font-size: 12px; }
  details { font-size: 13px; }
  details .field, details .chips { margin-top: 10px; }
  summary { cursor: pointer; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { all: unset; cursor: pointer; padding: 2px 9px; border: 1px solid var(--border); border-radius: 999px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; overflow-wrap: anywhere; }
  .chip:hover, .chip.on { background: var(--surface-hover); }
  .chip:focus-visible, .link:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .link { all: unset; cursor: pointer; color: var(--accent); text-decoration: underline; }
  .link:disabled { color: var(--text-subtle); cursor: default; }
  .now { display: flex; align-items: center; gap: 12px; }
  .grow { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; font-size: 13px; }
  .grow span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .spinner { width: 16px; height: 16px; flex: none; border: 2px solid var(--border); border-top-color: var(--accent); border-radius: 50%; animation: turn 0.9s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  .buttons { display: flex; gap: 8px; }
  .hunt .log { border: 1px solid var(--border-subtle); border-radius: 8px; }
  .hunt .log li { align-items: center; flex-wrap: wrap; }
  .hunt .log .summary { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .verdict { font-size: 12px; padding: 1px 8px; border-radius: 999px; background: var(--neutral-bg); color: var(--neutral-fg); }
  .verdict.good { background: var(--ok-bg); color: var(--ok-fg); }
  .verdict.bad { background: var(--err-bg); color: var(--err-fg); }
  .output { flex-basis: 100%; font-size: 12px; }
  .output pre { max-height: 220px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; margin: 6px 0 0; }
</style>
