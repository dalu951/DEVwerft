<script lang="ts">
  import { openInEditor } from "$lib/files.svelte";
  import { kindForm } from "$lib/forge";
  import { hooksConsent, toolLabel, type HarnessKind } from "$lib/harness";
  import { harnessLabels } from "$lib/models";
  import {
    reviewApi,
    severityLabel,
    verdictLabel,
    type Review,
    type ReviewItem,
    type ReviewOverview,
    type ReviewSettings,
  } from "$lib/review";

  let { repo }: { repo: string } = $props();

  let overview = $state<ReviewOverview | null>(null);
  let allowed = $state<HarnessKind[]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  /** Laufende Prüfungen: Nummer → letzter Arbeitsschritt. */
  let running = $state<Record<number, string>>({});
  /** Aufgeklappte Ergebnisse, bearbeitbar bis zum Senden. */
  let open = $state<number | null>(null);
  let draft = $state<Review | null>(null);

  const words = $derived(overview ? kindForm[overview.kind] : kindForm["git-hub"]);
  const harnessOptions = $derived(harnessLabels.filter((h) => allowed.includes(h.kind)));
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
      if (item.running && !(item.pr.number in running)) running[item.pr.number] = "läuft im Hintergrund";
    }
  }

  function save(patch: Partial<ReviewSettings>) {
    if (!overview) return;
    const settings = { ...overview.settings, ...patch };
    overview.settings = settings;
    run(() => reviewApi.saveSettings(repo, settings));
  }

  async function start(item: ReviewItem) {
    const number = item.pr.number;
    error = null;
    notice = null;
    running[number] = "holt die Änderungen …";
    try {
      await reviewApi.start(repo, number, hooksConsent(), (event) => {
        if (event.kind === "activity") {
          running[number] = `${toolLabel(event.tool)} ${event.detail}`.trim();
        } else {
          delete running[number];
          if (event.kind === "failed") {
            error = `#${number}: ${event.message}`;
          } else {
            notice = event.review.posted
              ? `#${number} geprüft, Kommentar ist beim Dienst.`
              : `#${number} geprüft. Sieh dir das Ergebnis an und schick es ab.`;
            show(event.review);
          }
          load().catch((err) => (error = String(err)));
        }
      });
    } catch (err) {
      delete running[number];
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
      notice = `Kommentar zu #${review.number} gesendet.`;
      open = null;
      draft = null;
      await load();
    });
  }

  function status(item: ReviewItem): { text: string; tone: string } {
    if (item.pr.number in running) return { text: "wird geprüft", tone: "ui-neutral" };
    const r = item.review;
    if (!r) return item.watched ? { text: "noch nicht geprüft", tone: "ui-neutral" } : { text: "wird übersprungen", tone: "ui-neutral" };
    const tone = r.verdict === "approve" ? "ui-ok" : r.verdict === "comment" ? "ui-warn" : "ui-err";
    return { text: verdictLabel[r.verdict] + (r.posted ? " · gesendet" : ""), tone };
  }

  function when(seconds: number): string {
    return new Date(seconds * 1000).toLocaleString("de-DE", { dateStyle: "short", timeStyle: "short" });
  }

  run(load);
</script>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if overview}
  <section class="card settings">
    <label class="switch">
      <input type="checkbox" checked={overview.settings.auto} onchange={(e) => save({ auto: e.currentTarget.checked })} disabled={busy} />
      <span>
        <strong>Neue {words.prName} automatisch prüfen</strong>
        <span class="muted">Alle zehn Minuten, solange DEVwerft läuft. Neue Commits werden erneut geprüft, Entwürfe nicht.</span>
      </span>
    </label>
    <label class="switch">
      <input type="checkbox" checked={overview.settings.post_automatically} onchange={(e) => save({ post_automatically: e.currentTarget.checked })} disabled={busy} />
      <span>
        <strong>Ergebnis direkt als Kommentar senden</strong>
        <span class="muted">Sonst siehst du es erst hier und entscheidest selbst.</span>
      </span>
    </label>
    <label class="switch">
      <input type="checkbox" checked={overview.settings.include_own} onchange={(e) => save({ include_own: e.currentTarget.checked })} disabled={busy} />
      <span>
        <strong>Auch eigene {words.prName} prüfen</strong>
        <span class="muted">Zum Beispiel die, die deine Agenten geöffnet haben.</span>
      </span>
    </label>
    <label class="inline">
      <span>Prüft mit</span>
      <select class="ui-input" value={overview.settings.harness} onchange={(e) => save({ harness: e.currentTarget.value as HarnessKind })} disabled={busy} aria-label="Agent für Reviews">
        {#each harnessOptions as h}<option value={h.kind}>{h.label}</option>{/each}
      </select>
    </label>
  </section>

  <div class="toolbar">
    <span class="muted">{overview.repo} · offene {words.prName}</span>
    <span class="spacer"></span>
    <button class="secondary" onclick={() => run(load)} disabled={busy}>Neu laden</button>
  </div>

  {#if overview.items.length === 0}
    <section class="card empty">
      <p><strong>Keine offenen {words.prName}</strong></p>
      <p class="muted">Sobald jemand einen {words.prShort} öffnet, erscheint er hier.</p>
    </section>
  {:else}
    <ul class="items card">
      {#each overview.items as item (item.pr.number)}
        {@const s = status(item)}
        <li>
          <div class="row">
            <div class="main">
              <div class="title">
                <span class="num">#{item.pr.number}</span>
                <a class="text" href={item.pr.html_url} target="_blank" rel="noreferrer">{item.pr.title}</a>
                {#if item.pr.draft}<span class="ui-badge ui-neutral">Entwurf</span>{/if}
              </div>
              <div class="meta">
                {item.pr.author} · {item.pr.head} → {item.pr.base}
                {#if item.review && !(item.pr.number in running)} · geprüft {when(item.review.reviewed_at)} mit {label(item.review.harness)}{/if}
                {#if item.pr.number in running}<span class="activity">· {running[item.pr.number]}</span>{/if}
              </div>
            </div>
            <div class="side">
              <span class="ui-badge {s.tone}">{s.text}</span>
              {#if item.review && !(item.pr.number in running)}
                <button class="secondary" onclick={() => toggle(item)} aria-expanded={open === item.pr.number}>
                  {open === item.pr.number ? "Zuklappen" : `Ergebnis (${item.review.findings.length})`}
                </button>
              {/if}
              <button class="primary" onclick={() => start(item)} disabled={item.pr.number in running}>
                {item.review ? "Erneut prüfen" : "Jetzt prüfen"}
              </button>
            </div>
          </div>

          {#if open === item.pr.number && draft}
            <div class="result">
              <p class="summary">{draft.summary || "Keine Zusammenfassung."}</p>
              {#if draft.truncated}<p class="muted small">Der Diff war sehr groß, geprüft wurde nur der Anfang.</p>{/if}
              {#if draft.findings.length}
                <ul class="findings">
                  {#each draft.findings as f, i}
                    <li>
                      <span class="sev sev-{f.severity}">{severityLabel[f.severity]}</span>
                      <div class="finding">
                        {#if f.file}<button class="loc" onclick={() => openInEditor(repo, f.file, f.line ?? 1)} title="Im Editor öffnen (Stand deines Projektordners)"><code>{f.file}{f.line ? `:${f.line}` : ""}</code></button>{/if}
                        <span>{f.message}</span>
                      </div>
                      {#if !draft.posted}
                        <button class="ghost" onclick={() => removeFinding(i)} title="Diesen Befund nicht senden" aria-label="Befund entfernen">✕</button>
                      {/if}
                    </li>
                  {/each}
                </ul>
              {:else}
                <p class="muted">Keine Befunde.</p>
              {/if}
              <div class="row-end">
                {#if draft.posted}
                  <span class="muted">Dieser Stand ist schon kommentiert.</span>
                {:else}
                  <button class="primary" onclick={post} disabled={busy}>Als Kommentar senden</button>
                {/if}
              </div>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
{:else if !error}
  <p class="muted">Lade offene Pull Requests …</p>
{/if}

<style>
  .spacer { flex: 1; }
  .settings { display: grid; gap: 12px; padding: 16px 18px; margin-bottom: 16px; }
  .switch { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .switch input { margin-top: 3px; }
  .switch > span { display: flex; flex-direction: column; gap: 2px; }
  .switch .muted { font-size: 12.5px; }
  .inline { display: flex; align-items: center; gap: 8px; }
  .inline span { color: #71717a; }
  .inline select { width: auto; padding: 6px 8px; }
  ul.items { list-style: none; margin: 0; padding: 0; }
  ul.items > li { padding: 14px 18px; border-bottom: 1px solid #f4f4f5; }
  ul.items > li:last-child { border-bottom: 0; }
  .row { display: flex; gap: 16px; }
  .main { flex: 1; min-width: 0; }
  .title { display: flex; align-items: center; gap: 8px; }
  .num { color: #71717a; font-variant-numeric: tabular-nums; }
  .text { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: inherit; text-decoration: none; }
  .text:hover { text-decoration: underline; }
  .meta { color: #71717a; font-size: 12.5px; margin-top: 4px; }
  .activity { color: #2563eb; }
  .side { display: flex; gap: 8px; align-items: center; }
  .side button { white-space: nowrap; }
  .result { margin-top: 12px; padding: 12px 14px; border-radius: 10px; background: #fafafa; }
  .summary { margin: 0 0 10px; }
  .small { font-size: 12px; margin: 0 0 8px; }
  .findings { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
  .findings li { display: flex; gap: 10px; align-items: flex-start; }
  .finding { flex: 1; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .finding code { font-size: 12px; color: #52525b; overflow-wrap: anywhere; }
  .finding .loc { all: unset; cursor: pointer; align-self: flex-start; }
  .finding .loc:hover code { color: #2563eb; text-decoration: underline; }
  .sev { font-size: 11.5px; font-weight: 600; padding: 1px 8px; border-radius: 999px; white-space: nowrap; min-width: 52px; text-align: center; }
  .sev-critical { background: #fee2e2; color: #991b1b; }
  .sev-high { background: #ffedd5; color: #9a3412; }
  .sev-medium { background: #fef9c3; color: #854d0e; }
  .sev-low { background: #e0f2fe; color: #075985; }
  .ghost { all: unset; cursor: pointer; color: #a1a1aa; padding: 0 4px; }
  .ghost:hover { color: #ef4444; }
  .ghost:focus-visible { outline: 2px solid #2563eb; }
  .row-end { display: flex; justify-content: flex-end; align-items: center; gap: 8px; margin-top: 12px; }
  @media (prefers-color-scheme: dark) {
    ul.items > li { border-color: #27272a; }
    .result { background: #18181b; }
    .finding code { color: #a1a1aa; }
  }
</style>
