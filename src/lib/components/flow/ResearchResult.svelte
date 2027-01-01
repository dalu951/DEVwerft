<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { roleLabel, skillLabel, type KnowledgeHit, type ResearchReport, type Route } from "#lib/research";

  let {
    report,
    route,
    hits = [],
    planned = null,
  }: { report: ResearchReport; route: Route; hits?: KnowledgeHit[]; planned?: string[] | null } = $props();
</script>

<section class="ui-card result" aria-label={t("research.result.aria")}>
  <div class="head">
    <div>
      <span class="ui-muted label">{t("research.result.label")}</span>
      <h2>{report.title}</h2>
    </div>
    <span class="ui-badge {route === 'direct' ? 'ui-ok' : 'ui-warn'}">
      {route === "direct" ? t("research.route.direct") : t("research.route.roadmap")}
    </span>
  </div>
  <p class="summary">{report.summary}</p>

  <div class="grid">
    {#if report.libraries.length > 0}
      <div class="block">
        <h3>{t("research.libraries")}</h3>
        <ul>
          {#each report.libraries as l, i (`${l.ecosystem}:${l.name}:${i}`)}
            <li>
              <span class="name">{l.name}</span>
              <span class="ui-badge {l.present ? 'ui-neutral' : 'ui-warn'}">{l.present ? t("research.library.present") : t("research.library.new")}</span>
              {#if l.reason}<span class="ui-muted why">{l.reason}</span>{/if}
            </li>
          {/each}
        </ul>
      </div>
    {/if}
    {#if report.skills.length > 0}
      <div class="block">
        <h3>{t("research.skills")}</h3>
        <ul>
          {#each report.skills as s, i (`${s.name}:${i}`)}
            <li>
              <span class="name">{s.name.replace(/^skill:/, "")}</span>
              <span class="ui-badge {s.state === 'installed' || s.state === 'added' ? 'ui-ok' : 'ui-neutral'}">{skillLabel(s.state)}</span>
              {#if s.reason}<span class="ui-muted why">{s.reason}</span>{/if}
            </li>
          {/each}
        </ul>
      </div>
    {/if}
    {#if report.agents.length > 0}
      <div class="block">
        <h3>{t("research.agents")}</h3>
        <ul>
          {#each report.agents as a, i (`${a.role}:${i}`)}
            <li><span class="name">{roleLabel(a.role)}</span>{#if a.reason}<span class="ui-muted why">{a.reason}</span>{/if}</li>
          {/each}
        </ul>
      </div>
    {/if}
    {#if report.relevant_files.length > 0}
      <div class="block">
        <h3>{t("research.files")}</h3>
        <ul>
          {#each report.relevant_files.slice(0, 8) as f, i (`${f}:${i}`)}<li><code>{f}</code></li>{/each}
          {#if report.relevant_files.length > 8}<li class="ui-muted">{t("research.filesMore", { count: report.relevant_files.length - 8 })}</li>{/if}
        </ul>
      </div>
    {/if}
  </div>

  {#if report.subtasks.length > 0}
    <div class="block">
      <h3>{t("research.subtasks")}</h3>
      <ol class="subtasks">
        {#each report.subtasks as sub, i (`${sub.title}:${i}`)}
          <li>
            <span class="name">{sub.title}</span>
            <span class="ui-muted">{[t("research.hours", { hours: sub.estimate_hours }), sub.depends_on.length > 0 ? t("research.after", { list: sub.depends_on.join(", ") }) : "", planned?.[i] ?? ""].filter(Boolean).join(" · ")}</span>
          </li>
        {/each}
      </ol>
    </div>
  {/if}

  {#if report.risks.length > 0 || report.questions.length > 0 || hits.length > 0}
    <details>
      <summary>{t("research.details")}</summary>
      {#if report.risks.length > 0}
        <h3>{t("research.risks")}</h3>
        <ul>{#each report.risks as r, i (`${i}:${r}`)}<li>{r}</li>{/each}</ul>
      {/if}
      {#if report.questions.length > 0}
        <h3>{t("research.questions")}</h3>
        <ul>{#each report.questions as q, i (`${i}:${q}`)}<li>{q}</li>{/each}</ul>
      {/if}
      {#if hits.length > 0}
        <h3>{t("research.fromLudmanager")}</h3>
        <ul>{#each hits as h, i (`${i}:${h.title}`)}<li><span class="name">{h.title}</span> <span class="ui-muted why">{h.snippet}</span></li>{/each}</ul>
      {/if}
    </details>
  {/if}
</section>

<style>
  .result { display: flex; flex-direction: column; gap: 12px; margin-top: 16px; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .label { font-size: 12px; }
  h2 { font-size: 15px; margin: 2px 0 0; }
  h3 { font-size: 12px; font-weight: 600; text-transform: none; color: var(--text-soft); margin: 0 0 6px; }
  .summary { margin: 0; line-height: 1.5; font-size: 13px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 14px; }
  ul, ol { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 6px; font-size: 13px; }
  li { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .name { font-weight: 500; }
  .why { font-size: 12px; flex-basis: 100%; }
  .subtasks { counter-reset: n; }
  .subtasks li { counter-increment: n; display: grid; grid-template-columns: 22px 1fr; gap: 0 8px; }
  .subtasks li::before { content: counter(n); grid-row: span 2; display: grid; place-items: center; width: 20px; height: 20px; border-radius: 50%; background: #f4f4f5; font-size: 11px; }
  .subtasks .ui-muted { font-size: 12px; }
  details { font-size: 13px; }
  details h3 { margin-top: 10px; }
  summary { cursor: pointer; color: var(--text-soft); }
  code { font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) h3, :global(:root:not([data-theme="light"])) summary { color: var(--text-muted); }
    :global(:root:not([data-theme="light"])) .subtasks li::before { background: #27272a; }
  }
  :global(:root[data-theme="dark"]) h3, :global(:root[data-theme="dark"]) summary { color: var(--text-muted); }
  :global(:root[data-theme="dark"]) .subtasks li::before { background: #27272a; }
</style>
