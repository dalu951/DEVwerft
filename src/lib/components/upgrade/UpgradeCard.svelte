<script lang="ts">
  // Eine Umstellung: was gerade geschieht oder wie sie ausging (ADR-0091, ADR-0157).
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import AlarmList from "#lib/components/proof/AlarmList.svelte";
  import { said, t } from "#lib/i18n/index.svelte";
  import { checks, endingText, jumpText, placeText, type Hit, type Upgrade } from "#lib/upgrade.svelte";

  let {
    upgrade,
    stopping,
    busy,
    hasRemote,
    onStop,
    onResume,
    onPublish,
    onDiscard,
  }: {
    upgrade: Upgrade;
    stopping: boolean;
    busy: boolean;
    hasRemote: boolean;
    onStop: () => void;
    onResume: () => void;
    onPublish: () => void;
    onDiscard: () => void;
  } = $props();

  const s = $derived(upgrade.state);
  const running = $derived(!s.ending);
  const result = $derived(endingText(upgrade));
  const done = $derived(s.ending?.kind === "done");
  const shown = $derived(checks(s));
  // Wer nicht fertig wurde, will wissen, warum. Sonst genügt das Ergebnis.
  const known = $derived(s.finds.total > 0 || s.before.length > 0);
</script>

{#snippet places(title: string, hits: (Hit & { why?: string })[], warn = false)}
  {#if hits.length}
    <section class:warn>
      <h4>{title}</h4>
      <ul>
        {#each hits as hit, i (i)}
          <li><span class="mono">{placeText(hit)}</span> {hit.why ?? hit.text}</li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

<article class="card upgrade" aria-label={jumpText(upgrade.jump)}>
  <div class="head">
    <h3 class="mono">{jumpText(upgrade.jump)}</h3>
    {#if running}
      <button class="secondary" onclick={onStop} disabled={stopping}>{t(stopping ? "upgrade.stopping" : "upgrade.stop")}</button>
    {/if}
  </div>

  {#if running}
    <div class="now" role="status"><span class="spinner" aria-hidden="true"></span><strong>{result.text}</strong></div>
  {:else}
    <p class="outcome {result.tone}" role="status">
      {result.text}
      {#if upgrade.pr_url}<a href={upgrade.pr_url} target="_blank" rel="noreferrer">{t("upgrade.prLink")}</a>{/if}
    </p>
  {/if}
  {#if s.ending?.kind === "stopped" && s.ending.detail}
    <details open={s.ending.detail.length < 400}><summary>{t("upgrade.output")}</summary><pre>{said(s.ending.detail)}</pre></details>
  {/if}
  {#if s.restarted}<p class="muted">{t("upgrade.restarted")}</p>{/if}
  {#if s.summary}<p>{s.summary}</p>{/if}

  {#if s.steps.length}
    <ol>
      {#each s.steps as step, i (i)}
        <li class:finished={step.done}>{step.title}<span aria-hidden="true">{step.done ? " ✓" : ""}</span></li>
      {/each}
    </ol>
  {/if}

  {#if s.untested && !running}<p class="outcome warn">{t("upgrade.untested")}</p>{/if}
  <AlarmList items={s.alarms} />
  {@render places(t("upgrade.leftovers"), s.leftovers, true)}
  {@render places(t("upgrade.muted"), s.muted, true)}

  {#if known}
    <details>
      <summary>{t("upgrade.details")}</summary>
      <div class="details">
        {#if s.finds.total}<p>{t("upgrade.finds", { count: s.finds.total, files: s.finds.files })}</p>{/if}
        {#if s.companions.length}<p>{t("upgrade.companions", { list: s.companions.map((c) => `${c.name} ${c.version}`).join(", ") })}</p>{/if}
        {#if s.origins.length}
          <section>
            <h4>{t("upgrade.guide")}</h4>
            <ul>
              {#each s.origins as origin (origin.url)}<li><a href={origin.url} target="_blank" rel="noreferrer">{origin.title}</a></li>{/each}
            </ul>
            {#if s.left_out}<p class="muted">{t("upgrade.leftOut", { count: s.left_out })}</p>{/if}
          </section>
        {:else if s.summary || s.steps.length}
          <p>{t("upgrade.noGuide")}</p>
        {/if}
        {#if shown.notes.length}
          <section>
            <h4>{t(shown.after ? "upgrade.checksAfter" : "upgrade.checksBefore")}</h4>
            <ul>
              {#each shown.notes as check, i (i)}<li>{said(check.name)}: {t(`upgrade.check.${check.outcome}`)}</li>{/each}
            </ul>
          </section>
        {/if}
        {@render places(t("upgrade.kept"), s.kept)}
      </div>
    </details>
  {/if}
  <HiddenNotes items={s.hidden} />

  {#if !running}
    {#if upgrade.copy}<p class="muted">{t("upgrade.copyHint", { copy: upgrade.copy })}</p>{/if}
    {#if s.resumable}<p class="muted">{t("upgrade.resumeHint")}</p>{/if}
    <div class="buttons">
      <button class="secondary" onclick={onDiscard} disabled={busy}>{t(upgrade.copy ? "upgrade.discard" : "upgrade.remove")}</button>
      {#if s.resumable}<button class="primary" onclick={onResume} disabled={busy}>{t("resume.now")}</button>{/if}
      {#if done && !upgrade.published}
        <button class="primary" onclick={onPublish} disabled={busy}>{busy ? t("upgrade.proposing") : t(hasRemote ? "upgrade.propose" : "upgrade.keepBranch")}</button>
      {/if}
    </div>
  {/if}
</article>

<style>
  .upgrade { display: flex; flex-direction: column; gap: 10px; padding: 14px 20px; font-size: 13px; }
  .upgrade p, h3, h4 { margin: 0; }
  h3 { font-size: 14px; }
  h4 { font-size: 13px; margin-bottom: 4px; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; overflow-wrap: anywhere; }
  li .mono { font-size: 12px; margin-right: 6px; }
  .now { display: flex; align-items: center; gap: 12px; }
  .spinner { width: 16px; height: 16px; flex: none; border: 2px solid var(--border); border-top-color: var(--accent); border-radius: 50%; animation: turn 0.9s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  .outcome { padding: 8px 12px; border-radius: 8px; background: var(--neutral-bg); color: var(--neutral-fg); font-weight: 500; }
  .outcome.ok { background: var(--ok-bg); color: var(--ok-fg); }
  .outcome.warn { background: var(--warn-bg); color: var(--warn-fg); }
  .outcome a { color: inherit; margin-left: 6px; }
  ol, ul { margin: 0; padding-left: 20px; display: grid; gap: 4px; }
  ul { max-height: 260px; overflow: auto; }
  li { overflow-wrap: anywhere; }
  .finished { color: var(--text-muted); }
  section.warn { background: var(--warn-bg); color: var(--warn-fg); border-radius: 10px; padding: 10px 14px; }
  summary { cursor: pointer; font-weight: 500; }
  pre { margin: 6px 0 0; padding: 8px 10px; border-radius: 8px; background: var(--neutral-bg); color: var(--neutral-fg); font-size: 12px; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 260px; overflow: auto; }
  .details { display: grid; gap: 10px; margin-top: 8px; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; }
</style>
