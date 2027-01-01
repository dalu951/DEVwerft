<script lang="ts">
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { areaOf, figureText, isQuiet, spentText, weekLabel, type Target, type Week } from "#lib/week";

  // Wochenüberblick über alle Projekte (ADR-0147). Jede Zahl ist ein Knopf zu ihrer Quelle.
  let { week, waiting, onGo, onRead }: { week: Week; waiting: number; onGo: (target: Target) => void; onRead: () => void } = $props();

  const FEW = 5;
  let all = $state(false);
  const quiet = $derived(isQuiet(week));
  const shown = $derived(all ? week.projects : week.projects.slice(0, FEW));
  const hidden = $derived(week.projects.length - shown.length);
  const unread = $derived(new Intl.ListFormat(i18n.locale).format(week.unread.map((s) => t(`week.source.${s}`))));
  const costs: Target = { area: "Modelle", project: null };

  const toList = () => document.getElementById("inbox-first")?.focus();
</script>

<section class="ui-card week" aria-labelledby="h-week">
  <div class="head">
    <h2 id="h-week">{t("week.title")}</h2>
    <span class="ui-muted">{weekLabel(week.span.monday)}</span>
    <button class="ui-btn" onclick={onRead}>{t("week.read")}</button>
  </div>
  {#if quiet}
    <p>{t("week.quiet")}</p>
  {:else}
    {#if week.unread.length}<p class="ui-badge ui-warn wrap" role="status">{t("week.unread", { list: unread })}</p>{/if}
    <dl>
      {#if week.usage.runs}
        <div>
          <dt>{t("week.total")}</dt>
          <dd><button class="source" onclick={() => onGo(costs)}>{spentText(week.usage)}</button></dd>
        </div>
      {/if}
      {#each shown as row (row.project)}
        <div>
          <dt title={row.project}>{row.name}</dt>
          <dd>
            {#each row.figures as figure (figure.what)}
              <button class="source" onclick={() => onGo({ area: areaOf(figure.what), project: row.project })}>{figureText(figure)}</button>
            {/each}
            {#if row.usage.runs}<button class="source" onclick={() => onGo(costs)}>{spentText(row.usage)}</button>{/if}
          </dd>
        </div>
      {/each}
    </dl>
    {#if hidden || waiting}
      <div class="foot">
        {#if hidden}<button class="ui-btn" onclick={() => (all = true)}>{t("week.more", { count: hidden })}</button>{/if}
        {#if waiting}<button class="source" onclick={toList}>{t("week.waiting", { count: waiting })}</button>{/if}
      </div>
    {/if}
  {/if}
</section>

<style>
  .week { display: grid; gap: 12px; margin: 20px 0 24px; padding: 16px; }
  .head { display: flex; align-items: baseline; gap: 10px; flex-wrap: wrap; font-size: 13px; }
  .head h2 { margin: 0; }
  .head .ui-btn { margin-left: auto; }
  p { margin: 0; line-height: 1.5; }
  .wrap { white-space: normal; border-radius: 8px; padding: 8px 12px; }
  dl { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; margin: 0; }
  dl > div { display: grid; grid-template-columns: 180px minmax(0, 1fr); gap: 4px 14px; align-items: baseline; }
  dt { font-weight: 500; color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  dd { margin: 0; display: flex; flex-wrap: wrap; gap: 4px 16px; font-size: 13.5px; }
  .source { all: unset; cursor: pointer; line-height: 1.5; text-decoration: underline; text-decoration-color: var(--text-muted); text-underline-offset: 3px; }
  .source:hover { color: var(--accent); text-decoration-color: currentColor; }
  .source:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 3px; }
  .foot { display: flex; align-items: center; gap: 16px; flex-wrap: wrap; font-size: 13.5px; }
  @media (max-width: 620px) {
    dl > div { grid-template-columns: minmax(0, 1fr); }
  }
</style>
