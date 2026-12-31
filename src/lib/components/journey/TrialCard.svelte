<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import TrialPicture from "#lib/components/journey/TrialPicture.svelte";
  import { ago } from "#lib/ideas";
  import { t, said } from "#lib/i18n/index.svelte";
  import { doneSteps, failureText, featureState, keptText, lookChanges, stepText, trialApi, trialSummary, weightText, type TrialReport } from "#lib/trial";

  let {
    report,
    path,
    ready,
    onShow,
    load = (name) => trialApi.picture(path, name),
    lacking = [],
  }: {
    report: TrialReport | null;
    /** Der Projektordner. Am Handy unbekannt, dort holt `load` die Bilder. */
    path: string;
    /** Das Produkt ist fertig und ruht, es kann also vorgeführt werden. */
    ready: boolean;
    onShow: () => Promise<unknown>;
    load?: (name: string) => Promise<string>;
    /** Angaben, ohne die etwas Übernommenes nicht läuft (ADR-0127). */
    lacking?: string[];
  } = $props();

  let fetching = $state(false);
  let error = $state<string | null>(null);
  let large = $state<{ src: string; alt: string } | null>(null);
  let opened = $state<Record<string, boolean>>({});

  const missing = $derived(report?.unseen?.reason === "no-browser");
  const weight = $derived(report && weightText(report));
  const changes = $derived(report ? lookChanges(report) : []);
  // Veränderte Ansichten stehen unten, neben dem Bild von vorher.
  const pictures = $derived((report?.pictures ?? []).filter((name) => !changes.some((c) => c.now === name)));
  const open = (src: string, alt: string) => (large = { src, alt });

  async function show() {
    error = null;
    try {
      // Inzwischen kann einer installiert sein.
      if (missing && !(await trialApi.browser())) {
        fetching = true;
        await trialApi.fetchBrowser();
      }
      await onShow();
    } catch (err) {
      error = String(err);
    } finally {
      fetching = false;
    }
  }
</script>

<section class="ui-card" aria-labelledby="trial-title">
  <div class="top">
    <h2 id="trial-title">{t("trial.title")}</h2>
    {#if report}<span class="ui-muted small">{ago(report.at)}</span>{/if}
  </div>
  <p class="summary">{report?.unseen?.reason === "needs-setup" && lacking.length ? t("takeover.unseen", { names: lacking.join(", ") }) : report ? trialSummary(report) : t("trial.never")}</p>
  {#if report?.unseen?.reason === "browser" && report.unseen.message}<p class="ui-muted small"><Pointed text={said(report.unseen.message)} /></p>{/if}

  {#if report}
    {#if report.faults.length}
      <ul class="faults">
        {#each report.faults as fault (fault.kind)}<li><span class="ui-badge ui-warn">!</span> {t(`trial.fault.${fault.kind}`)}</li>{/each}
      </ul>
    {/if}
    {#if pictures.length}
      <div class="pictures">
        {#each pictures as name (name)}
          {const phone = $derived(name === "start-handy.png")}
          {const caption = $derived(t(phone ? "trial.picture.phone" : "trial.picture.computer"))}
          <TrialPicture {load} {name} at={report.at} {phone} {caption} alt={caption} onOpen={open} />
        {/each}
      </div>
    {/if}
    {#if weight}<p class="ui-muted small">{weight}</p>{/if}
    {#if changes.length}
      <div class="look">
        <h3>{t("trial.look.title")}</h3>
        <p>{t("trial.look.hint")}</p>
        <div class="views">
          {#each changes as { view, before, now } (view)}
            {const phone = $derived(view === "phone")}
            <div class={["pictures pair", { phone }]}>
              {#each [["before", before], ["after", now]] as const as [when, name] (when)}
                {const caption = $derived(t(`trial.picture.${when}`))}
                {const alt = $derived(t("trial.picture.alt", { name: t(`trial.picture.${view}`), when: caption }))}
                <TrialPicture {load} {name} at={report.at} {phone} caption={alt} {alt} onOpen={open} />
              {/each}
            </div>
          {/each}
        </div>
      </div>
    {/if}
    {#if !report.unseen && report.features.length}
      <ul class="features">
        {#each report.features as f (f.feature)}
          {const state = $derived(featureState(f))}
          {const steps = $derived(doneSteps(f))}
          {const lasting = $derived(keptText(f))}
          <li>
            {#if f.route}
              <details bind:open={opened[f.feature]}>
                <summary>
                  <span class="mark {state}" aria-hidden="true">{state === "works" ? "✓" : "!"}</span>
                  <span class="grow">{f.feature}</span>
                  <span class="ui-muted small">{t(`trial.state.${state}`)}</span>
                </summary>
                {#if opened[f.feature]}
                  <div class="proof">
                    {#if f.failure}<p>{failureText(f.failure)}</p>{/if}
                    {#if steps.length}
                      <ol>
                        {#each steps as step, i (i)}<li>{stepText(step)}</li>{/each}
                      </ol>
                    {/if}
                    {#if lasting}<p class="ui-muted small lasting">{lasting}</p>{/if}
                    <div class="pictures">
                      {#each [["before", f.before], ["after", f.after]] as const as [when, name] (when)}
                        {#if name}
                          {const caption = $derived(t(`trial.picture.${when}`))}
                          <TrialPicture
                            {load}
                            {name}
                            at={report.at}
                            {caption}
                            alt={t("trial.picture.alt", { name: f.feature, when: caption })}
                            onOpen={open}
                          />
                        {/if}
                      {/each}
                    </div>
                  </div>
                {/if}
              </details>
            {:else}
              <div class="row">
                <span class="mark" aria-hidden="true">–</span>
                <span class="grow">{f.feature}{#if f.skip}<span class="ui-muted small why">{f.skip}</span>{/if}</span>
                <span class="ui-muted small">{t(`trial.state.${state}`)}</span>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  {/if}

  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if ready && report?.unseen?.reason !== "no-page"}
    <div class="actions">
      <button class="ui-btn" onclick={show} disabled={fetching}>
        {#if fetching}{t("trial.fetching")}{:else if missing}{t("trial.fetch")}{:else}{t(report ? "trial.again" : "trial.first")}{/if}
      </button>
      {#if missing}<span class="ui-muted small hint">{t("trial.fetchHint")}</span>{/if}
    </div>
  {/if}
</section>

<Dialog open={large !== null} label={large?.alt ?? ""} wide onClose={() => (large = null)}>
  {#if large}
    <div class="zoom"><img class="large" src={large.src} alt={large.alt} /></div>
    <button class="ui-btn" onclick={() => (large = null)}>{t("trial.picture.close")}</button>
  {/if}
</Dialog>

<style>
  .top { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 8px 0 0; line-height: 1.5; }
  .small { font-size: 12px; }
  .pictures { display: flex; gap: 14px; align-items: flex-end; margin-top: 14px; }
  .look { margin-top: 14px; padding-top: 12px; border-top: 1px solid var(--border); }
  .look h3 { font-size: 14px; margin: 0; }
  .views { display: flex; flex-wrap: wrap; gap: 0 22px; }
  .pair { flex: 1 1 320px; align-items: flex-start; }
  .pair.phone { flex: 0 0 auto; }
  .faults, .features { list-style: none; margin: 12px 0 0; padding: 0; }
  .faults li { padding: 4px 0; }
  .features > li { border-top: 1px solid var(--border); }
  summary, .row { display: flex; gap: 12px; align-items: center; padding: 9px 0; }
  summary { cursor: pointer; list-style: none; }
  summary::-webkit-details-marker { display: none; }
  summary::after { content: "›"; color: var(--text-subtle); transition: transform 0.15s; }
  details[open] summary::after { transform: rotate(90deg); }
  .grow { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .why { display: block; margin-top: 2px; }
  .mark { width: 16px; text-align: center; color: var(--text-subtle); }
  .mark.works { color: var(--ok-fg); }
  .mark.fails { color: var(--err-fg); font-weight: 700; }
  .proof { padding: 0 0 14px 28px; }
  .proof p { margin-top: 0; }
  .proof .lasting { margin-top: 8px; }
  ol { margin: 6px 0 0; padding-left: 20px; line-height: 1.7; font-size: 13px; }
  .actions { display: flex; align-items: center; gap: 12px; margin-top: 14px; }
  .actions .ui-btn { flex-shrink: 0; }
  .hint { line-height: 1.5; }
  .notice { margin: 12px 0 0; }
  .large { display: block; max-width: 100%; max-height: 72vh; margin: 0 auto 14px; border: 1px solid var(--border); border-radius: 8px; }
  /* Am Handy wäre es eingepasst nicht größer als vorher: dort lieber schieben. */
  @media (max-width: 520px) {
    .zoom { overflow: auto; max-height: 70vh; margin-bottom: 12px; }
    .zoom .large { width: auto; max-width: none; max-height: none; margin: 0; }
  }
</style>
