<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import AccountNote from "#lib/components/AccountNote.svelte";
  import BudgetHint from "#lib/components/BudgetHint.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { openInEditor } from "#lib/files.svelte";
  import { i18n, t, said } from "#lib/i18n/index.svelte";
  import { kindForm } from "#lib/forge";
  import PrTalks from "#lib/components/care/PrTalks.svelte";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import { hooksConsent, toolLabel, type HarnessKind } from "#lib/harness";
  import { harnessLabels } from "#lib/models";
  import {
    asksFirst,
    estimateText,
    opinionText,
    reviewApi,
    reviewerText,
    severityLabel,
    skipLabel,
    stepText,
    verdictLabel,
    type Review,
    type ReviewItem,
    type ReviewOverview,
    type ReviewPreview,
    type ReviewSettings,
  } from "#lib/review";

  let { repo }: { repo: string } = $props();

  let overview = $state<ReviewOverview | null>(null);
  let allowed = $state<HarnessKind[]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  /** Laufende Prüfungen: Nummer → letzter Arbeitsschritt. */
  let running = $state<Record<number, string>>({});
  /** Welcher Teil gerade geprüft wird, bleibt neben dem Arbeitsschritt stehen. */
  let steps = $state<Record<number, string>>({});
  /** Vorschau eines großen Pull Requests, bis der Mensch entscheidet. */
  let asked = $state<{ item: ReviewItem; preview: ReviewPreview } | null>(null);
  /** Aufgeklappte Ergebnisse, bearbeitbar bis zum Senden. */
  let open = $state<number | null>(null);
  let draft = $state<Review | null>(null);

  const words = $derived(overview ? kindForm[overview.kind] : kindForm["git-hub"]);
  const harnessOptions = $derived(harnessLabels.filter((h) => allowed.includes(h.kind)));
  /** Zweimal derselbe Agent wäre keine zweite Meinung. */
  const second = $derived(overview && overview.settings.second !== overview.settings.harness ? overview.settings.second : null);
  const label = (kind: HarnessKind) => harnessLabels.find((h) => h.kind === kind)?.label ?? kind;

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function load() {
    overview = await reviewApi.overview(repo);
    if (!allowed.length) allowed = await reviewApi.harnesses().catch(() => ["claude"] as HarnessKind[]);
    for (const item of overview.items) {
      if (item.running && !(item.pr.number in running)) running[item.pr.number] = t("review.background");
    }
  }

  function save(patch: Partial<ReviewSettings>) {
    if (!overview) return;
    const settings = { ...overview.settings, ...patch };
    overview.settings = settings;
    run(() => reviewApi.saveSettings(repo, settings));
  }

  function ended(number: number) {
    delete running[number];
    delete steps[number];
  }

  /** Große Pull Requests kosten mehr, deshalb steht vorher da, wie viel. */
  async function ask(item: ReviewItem) {
    const number = item.pr.number;
    error = null;
    notice = null;
    running[number] = t("review.fetching");
    try {
      const preview = await reviewApi.preview(repo, number);
      if (!asksFirst(preview)) return await start(item);
      asked = { item, preview };
    } catch (err) {
      error = String(err);
    }
    ended(number);
  }

  function confirm() {
    const item = asked?.item;
    asked = null;
    if (item) start(item);
  }

  async function stop(number: number) {
    running[number] = t("review.stopping");
    await reviewApi.stop(repo, number).catch((err) => (error = String(err)));
  }

  async function start(item: ReviewItem) {
    const number = item.pr.number;
    error = null;
    notice = null;
    running[number] = t("review.fetching");
    try {
      await reviewApi.start(repo, number, hooksConsent(), (event) => {
        if (event.kind === "progress") {
          if (event.step === "tool") {
            running[number] = `${toolLabel(event.tool)} ${event.detail}`.trim();
          } else {
            steps[number] = stepText(event);
            running[number] = "";
          }
        } else {
          ended(number);
          if (event.kind === "stopped") {
            notice = t("review.stopped", { number });
          } else if (event.kind === "failed") {
            error = `#${number}: ${said(event.message)}`;
          } else {
            notice = event.review.posted
              ? t("review.donePosted", { number })
              : t("review.doneDraft", { number });
            show(event.review);
          }
          load().catch((err) => (error = String(err)));
        }
      });
    } catch (err) {
      ended(number);
      error = String(err);
    }
  }

  function show(review: Review) {
    open = review.number;
    draft = structuredClone($state.snapshot(review)) as Review;
  }

  function toggle(item: ReviewItem) {
    if (open === item.pr.number) {
      open = null;
      draft = null;
    } else if (item.review) {
      show(item.review);
    }
  }

  function removeFinding(index: number) {
    draft?.findings.splice(index, 1);
  }

  function post() {
    const review = draft;
    if (!review) return;
    run(async () => {
      await reviewApi.post(repo, $state.snapshot(review) as Review);
      notice = t("review.sent", { number: review.number });
      open = null;
      draft = null;
      await load();
    });
  }

  function status(item: ReviewItem): { text: string; tone: string } {
    if (item.pr.number in running) return { text: t("review.checking"), tone: "ui-neutral" };
    const r = item.review;
    if (!r) return item.watched ? { text: t("review.notYet"), tone: "ui-neutral" } : { text: t("review.skipped"), tone: "ui-neutral" };
    const tone = r.verdict === "approve" ? "ui-ok" : r.verdict === "comment" ? "ui-warn" : "ui-err";
    return { text: verdictLabel[r.verdict] + (r.posted ? t("review.posted") : ""), tone };
  }

  function when(seconds: number): string {
    return new Date(seconds * 1000).toLocaleString(i18n.locale, { dateStyle: "short", timeStyle: "short" });
  }

  run(load);
</script>

<BudgetHint project={repo} />
{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if overview}
  <section class="card settings">
    <label class="switch">
      <input type="checkbox" checked={overview.settings.auto} onchange={(e) => save({ auto: e.currentTarget.checked })} disabled={busy} />
      <span>
        <strong>{t("review.auto", { prName: words.prName })}</strong>
        <span class="muted">{t("review.autoHint")}</span>
      </span>
    </label>
    <label class="switch">
      <input type="checkbox" checked={overview.settings.post_automatically} onchange={(e) => save({ post_automatically: e.currentTarget.checked })} disabled={busy} />
      <span>
        <strong>{t("review.postAuto")}</strong>
        <span class="muted">{t("review.postAutoHint")}</span>
      </span>
    </label>
    <label class="switch">
      <input type="checkbox" checked={overview.settings.include_own} onchange={(e) => save({ include_own: e.currentTarget.checked })} disabled={busy} />
      <span>
        <strong>{t("review.includeOwn", { prName: words.prName })}</strong>
        <span class="muted">{t("review.includeOwnHint")}</span>
      </span>
    </label>
    <label class="inline">
      <span>{t("review.checkedWith")}</span>
      <select class="ui-input" value={overview.settings.harness} onchange={(e) => save({ harness: e.currentTarget.value as HarnessKind })} disabled={busy} aria-label={t("review.agentLabel")}>
        {#each harnessOptions as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
      </select>
    </label>
    <label class="inline">
      <span>{t("review.second")}</span>
      <select class="ui-input" value={second ?? ""} onchange={(e) => save({ second: (e.currentTarget.value || null) as HarnessKind | null })} disabled={busy}>
        <option value="">{t("review.secondNone")}</option>
        {#each harnessOptions.filter((h) => h.kind !== overview?.settings.harness) as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
      </select>
    </label>
    {#if second}<p class="muted small">{t("review.secondHint", { first: label(overview.settings.harness), second: label(second) })}</p>{/if}
    {#if overview.settings.auto}
      <AccountNote harness={overview.settings.harness} project={repo} />
      {#if second}<AccountNote harness={second} project={repo} />{/if}
    {/if}
  </section>

  <div class="toolbar">
    <span class="muted">{t("review.openList", { repo: overview.repo, prName: words.prName })}</span>
    <span class="spacer"></span>
    <button class="secondary" onclick={() => run(load)} disabled={busy}>{t("review.reload")}</button>
  </div>

  {#if overview.items.length === 0}
    <section class="card empty">
      <p><strong>{t("review.emptyTitle", { prName: words.prName })}</strong></p>
      <p class="muted">{t("review.emptyHint", { prShort: words.prShort })}</p>
    </section>
  {:else}
    <ul class="items card">
      {#each overview.items as item (item.pr.number)}
        {const s = $derived(status(item))}
        <li>
          <div class="row">
            <div class="main">
              <div class="title">
                <span class="num">#{item.pr.number}</span>
                <a class="text" href={item.pr.html_url} target="_blank" rel="noreferrer">{item.pr.title}</a>
                {#if item.pr.draft}<span class="ui-badge ui-neutral">{t("review.draft")}</span>{/if}
              </div>
              <div class="meta">
                {item.pr.author} · {item.pr.head} → {item.pr.base}
                {#if item.review && !(item.pr.number in running)}{t("review.reviewedAt", { when: when(item.review.reviewed_at), agent: label(item.review.harness) })}{/if}
                {#if item.pr.number in running}<span class="activity" role="status">· {[steps[item.pr.number], running[item.pr.number]].filter(Boolean).join(" · ")}</span>{/if}
              </div>
            </div>
            <div class="side">
              <span class="ui-badge {s.tone}">{s.text}</span>
              {#if item.review && !(item.pr.number in running)}
                <button class="secondary" onclick={() => toggle(item)} aria-expanded={open === item.pr.number}>
                  {open === item.pr.number ? t("review.collapse") : t("review.result", { count: item.review.findings.length })}
                </button>
              {/if}
              {#if item.pr.number in steps || item.running}
                <button class="secondary" onclick={() => stop(item.pr.number)}>{t("review.stop")}</button>
              {:else}
                <button class="primary" onclick={() => ask(item)} disabled={item.pr.number in running}>
                  {item.review ? t("review.again") : t("review.now")}
                </button>
              {/if}
            </div>
          </div>

          {#if open === item.pr.number && draft}
            <div class="result">
              <p class="summary">{said(draft.summary) || t("review.noSummary")}</p>
              {#if draft.truncated}<p class="muted small">{t("review.truncated")}</p>{/if}
              {#if draft.reviewers.length}
                <ul class="reviewers">
                  {#each draft.reviewers as r (r.harness)}<li>{reviewerText(r)}</li>{/each}
                </ul>
              {/if}
              {#if draft.skipped.length}
                <details class="files" open={draft.skipped.length <= 5}>
                  <summary>{t("review.skippedFiles", { count: draft.skipped.length })}</summary>
                  <ul>
                    {#each draft.skipped as s (s.file)}<li><code>{s.file}</code> {skipLabel[s.reason]}</li>{/each}
                  </ul>
                </details>
              {/if}
              {#if draft.files.length}
                <details class="files">
                  <summary>{draft.parts > 1 ? t("review.filesParts", { count: draft.files.length, parts: draft.parts }) : t("review.files", { count: draft.files.length })}</summary>
                  <ul>
                    {#each draft.files as file (file)}<li><code>{file}</code></li>{/each}
                  </ul>
                </details>
              {/if}
              <HiddenNotes items={draft.hidden} />
              {#if draft.findings.length}
                <ul class="findings">
                  {#each draft.findings as f, i (f)}
                    <li>
                      <span class="sev sev-{f.severity}">{severityLabel[f.severity]}</span>
                      <div class="finding">
                        {#if f.file}<button class="loc" onclick={() => openInEditor(repo, f.file, f.line ?? 1)} title={t("review.openInEditor")}><code>{f.file}{f.line ? `:${f.line}` : ""}</code></button>{/if}
                        <span>{f.message}</span>
                        {#if f.found_by}<span class={["opinion", f.opinion && f.opinion.stance !== "agree" && "contested"]}>{opinionText(f)}</span>{/if}
                      </div>
                      {#if !draft.posted}
                        <button class="ghost" onclick={() => removeFinding(i)} title={t("review.dropFinding")} aria-label={t("review.dropFindingLabel")}>✕</button>
                      {/if}
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="muted">{t("review.noFindings")}</p>
              {/if}
              <div class="row-end">
                {#if draft.posted}
                  <span class="muted">{t("review.alreadyPosted")}</span>
                {:else}
                  <button class="primary" onclick={post} disabled={busy}>{t("review.post")}</button>
                {/if}
              </div>
            </div>
          {/if}
          <PrTalks {repo} number={item.pr.number} />
        </li>
      {/each}
    </ul>
  {/if}
{:else if !error}
  <p class="muted">{t("review.loading")}</p>
{/if}

<Dialog open={asked !== null} label={t("review.ask.title")} onClose={() => (asked = null)}>
  {#if asked}
    <h2>{t("review.ask.title")}</h2>
    <p>
      {t("review.ask.parts", {
        number: asked.item.pr.number,
        parts: asked.preview.parts,
        files: asked.preview.files.length,
        agents: asked.preview.reviewers.map(label).join(", "),
      })}
    </p>
    <p><strong>{estimateText(asked.preview)}</strong></p>
    {#if asked.preview.skipped.length}
      <details class="files">
        <summary>{t("review.skippedFiles", { count: asked.preview.skipped.length })}</summary>
        <ul>
          {#each asked.preview.skipped as s (s.file)}<li><code>{s.file}</code> {skipLabel[s.reason]}</li>{/each}
        </ul>
      </details>
    {/if}
    <p class="muted">{t("review.ask.hint")}</p>
    <div class="row-end">
      <button class="secondary" onclick={() => (asked = null)}>{t("review.ask.cancel")}</button>
      <button class="primary" onclick={confirm}>{t("review.ask.start")}</button>
    </div>
  {/if}
</Dialog>

<style>
  h2 { font-size: 16px; margin: 0 0 8px; }
  .reviewers, .files ul { list-style: none; margin: 0 0 10px; padding: 0; display: grid; gap: 4px; }
  .files { font-size: 13px; margin-bottom: 10px; }
  .files summary { cursor: pointer; font-weight: 500; }
  .files ul { margin-top: 6px; max-height: 220px; overflow: auto; }
  .files li { color: var(--text-muted); }
  .files code { color: var(--text); overflow-wrap: anywhere; }
  .opinion { font-size: 12.5px; color: var(--text-muted); }
  .opinion.contested { color: var(--warn-fg); background: var(--warn-bg); border-radius: 6px; padding: 2px 8px; align-self: flex-start; }
  .spacer { flex: 1; }
  .settings { display: grid; gap: 12px; padding: 16px 18px; margin-bottom: 16px; }
  .switch { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .switch input { margin-top: 3px; }
  .switch > span { display: flex; flex-direction: column; gap: 2px; }
  .switch .muted { font-size: 12.5px; }
  .inline { display: flex; align-items: center; gap: 8px; }
  .inline span { color: var(--text-muted); }
  .inline select { width: auto; padding: 6px 8px; }
  ul.items { list-style: none; margin: 0; padding: 0; }
  ul.items > li { padding: 14px 18px; border-bottom: 1px solid #f4f4f5; }
  ul.items > li:last-child { border-bottom: 0; }
  .row { display: flex; gap: 16px; }
  .main { flex: 1; min-width: 0; }
  .title { display: flex; align-items: center; gap: 8px; }
  .num { color: var(--text-muted); font-variant-numeric: tabular-nums; }
  .text { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: inherit; text-decoration: none; }
  .text:hover { text-decoration: underline; }
  .meta { color: var(--text-muted); font-size: 12.5px; margin-top: 4px; }
  .activity { color: var(--accent); }
  .side { display: flex; gap: 8px; align-items: center; }
  .side button { white-space: nowrap; }
  .result { margin-top: 12px; padding: 12px 14px; border-radius: 10px; background: #fafafa; }
  .summary { margin: 0 0 10px; white-space: pre-line; }
  .small { font-size: 12px; margin: 0 0 8px; }
  .findings { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
  .findings li { display: flex; gap: 10px; align-items: flex-start; }
  .finding { flex: 1; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .finding code { font-size: 12px; color: var(--text-soft); overflow-wrap: anywhere; }
  .finding .loc { all: unset; cursor: pointer; align-self: flex-start; }
  .finding .loc:hover code { color: var(--accent); text-decoration: underline; }
  .sev { font-size: 11.5px; font-weight: 600; padding: 1px 8px; border-radius: 999px; white-space: nowrap; min-width: 52px; text-align: center; }
  .sev-critical { background: var(--err-bg); color: var(--err-fg); }
  .sev-high { background: #ffedd5; color: #9a3412; }
  .sev-medium { background: var(--warn-bg); color: var(--warn-fg); }
  .sev-low { background: #e0f2fe; color: #075985; }
  .ghost { all: unset; cursor: pointer; color: var(--text-subtle); padding: 0 4px; }
  .ghost:hover { color: #ef4444; }
  .ghost:focus-visible { outline: 2px solid #2563eb; }
  .row-end { display: flex; justify-content: flex-end; align-items: center; gap: 8px; margin-top: 12px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) ul.items > li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .result { background: #18181b; }
    :global(:root:not([data-theme="light"])) .finding code { color: var(--text-muted); }
  }
  :global(:root[data-theme="dark"]) ul.items > li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .result { background: #18181b; }
  :global(:root[data-theme="dark"]) .finding code { color: var(--text-muted); }
</style>
