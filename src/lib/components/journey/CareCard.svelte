<script lang="ts">
  import { checkedLines, openPoints, renewalLines, reportSummary, type CareReport } from "#lib/careReport";
  import { ago } from "#lib/ideas";
  import { t } from "#lib/i18n/index.svelte";

  let {
    report,
    cares,
  }: {
    report: CareReport;
    /** DEVwerft darf von selbst nach dem Produkt sehen (ADR-0081). */
    cares: boolean;
  } = $props();

  const points = $derived(openPoints(report, cares));
</script>

<section class="ui-card" aria-labelledby="care-title">
  <div class="top">
    <h2 id="care-title">{t("careReport.title")}</h2>
    <span class="ui-muted small">{ago(report.at)}</span>
  </div>
  <p>{reportSummary(report)}</p>

  {#if points.length}
    <h3>{t("careReport.open")}</h3>
    <ul class="points">
      {#each points as point, i (i)}
        <li>
          <details>
            <summary>
              <span class="mark" aria-hidden="true">!</span>
              <span class="grow">{point.title}</span>
            </summary>
            <div class="inner">
              {#each point.meaning as line (line)}<p>{line}</p>{/each}
              {#if point.detail}<p class="ui-muted small">{point.detail}</p>{/if}
              {#if point.links.length}
                <p class="ui-muted small">
                  {t("careReport.more")}
                  {#each point.links as link (link.url)}<a class="ref" href={link.url} target="_blank" rel="noreferrer">{link.label}</a>{/each}
                </p>
              {/if}
            </div>
          </details>
        </li>
      {/each}
    </ul>
  {/if}

  <h3>
    {t("careReport.renewed")}
    {#if report.renewal && report.renewal.at !== report.at}<span class="ui-muted small when">{ago(report.renewal.at)}</span>{/if}
  </h3>
  {#if report.renewal}
    <ul class="plain">
      {#each renewalLines(report.renewal) as line (line)}<li>{line}</li>{/each}
    </ul>
    {#if report.renewal.blocks.length}
      <details class="which">
        <summary><span class="grow">{t("careReport.renewed.list")}</span></summary>
        <ul class="plain">
          {#each report.renewal.blocks as b, i (i)}<li>{t("careReport.renewed.from", { ...b })}</li>{/each}
        </ul>
      </details>
    {/if}
  {:else}
    <p>{t("careReport.renewed.nothing")}</p>
  {/if}

  <h3>{t("careReport.checked")}</h3>
  <ul class="plain">
    {#each checkedLines(report) as line (line)}<li>{line}</li>{/each}
  </ul>
</section>

<style>
  .top { display: flex; justify-content: space-between; align-items: baseline; gap: 12px; }
  h2 { font-size: 15px; margin: 0; }
  h3 { font-size: 13px; margin: 16px 0 0; }
  .when { font-weight: 400; margin-left: 6px; }
  p { margin: 8px 0 0; line-height: 1.5; }
  .small { font-size: 12px; }
  .points { list-style: none; margin: 6px 0 0; padding: 0; }
  .points > li { border-top: 1px solid var(--border); }
  summary { display: flex; gap: 12px; align-items: center; padding: 9px 0; cursor: pointer; list-style: none; }
  summary::-webkit-details-marker { display: none; }
  summary::after { content: "›"; color: var(--text-subtle); transition: transform 0.15s; }
  details[open] > summary::after { transform: rotate(90deg); }
  .grow { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .mark { width: 16px; text-align: center; color: var(--warn-fg); font-weight: 700; }
  .inner { padding: 0 0 14px 28px; overflow-wrap: anywhere; }
  .inner p:first-child { margin-top: 0; }
  .plain { margin: 6px 0 0; padding-left: 20px; line-height: 1.7; overflow-wrap: anywhere; }
  .ref { margin-left: 6px; color: var(--accent); }
  .which { font-size: 13px; }
</style>
