<script lang="ts">
  import { roleLabel, skillLabel, type KnowledgeHit, type ResearchReport, type Route } from "$lib/research";

  let {
    report,
    route,
    hits = [],
    planned = null,
  }: { report: ResearchReport; route: Route; hits?: KnowledgeHit[]; planned?: string[] | null } = $props();
</script>

<section class="ui-card result" aria-label="Ergebnis der Forschung">
  <div class="head">
    <div>
      <span class="ui-muted label">Ergebnis der Forschung</span>
      <h2>{report.title}</h2>
    </div>
    <span class="ui-badge {route === 'direct' ? 'ui-ok' : 'ui-warn'}">
      {route === "direct" ? "Wird direkt gebaut" : "Wird in die Roadmap eingeplant"}
    </span>
  </div>
  <p class="summary">{report.summary}</p>

  <div class="grid">
    {#if report.libraries.length > 0}
      <div class="block">
        <h3>Bibliotheken</h3>
        <ul>
          {#each report.libraries as l}
            <li>
              <span class="name">{l.name}</span>
              <span class="ui-badge {l.present ? 'ui-neutral' : 'ui-warn'}">{l.present ? "vorhanden" : "neu"}</span>
              {#if l.reason}<span class="ui-muted why">{l.reason}</span>{/if}
            </li>
          {/each}
        </ul>
      </div>
    {/if}
    {#if report.skills.length > 0}
      <div class="block">
        <h3>Skills</h3>
        <ul>
          {#each report.skills as s}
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
        <h3>Fachleute</h3>
        <ul>
          {#each report.agents as a}
            <li><span class="name">{roleLabel(a.role)}</span>{#if a.reason}<span class="ui-muted why">{a.reason}</span>{/if}</li>
          {/each}
        </ul>
      </div>
    {/if}
    {#if report.relevant_files.length > 0}
      <div class="block">
        <h3>Betroffene Dateien</h3>
        <ul>
          {#each report.relevant_files.slice(0, 8) as f}<li><code>{f}</code></li>{/each}
          {#if report.relevant_files.length > 8}<li class="ui-muted">und {report.relevant_files.length - 8} weitere</li>{/if}
        </ul>
      </div>
    {/if}
  </div>

  {#if report.subtasks.length > 0}
    <div class="block">
      <h3>Teilaufgaben</h3>
      <ol class="subtasks">
        {#each report.subtasks as t, i}
          <li>
            <span class="name">{t.title}</span>
            <span class="ui-muted">{[`ca. ${t.estimate_hours} h`, t.depends_on.length > 0 ? `nach ${t.depends_on.join(", ")}` : "", planned?.[i] ?? ""].filter(Boolean).join(" · ")}</span>
          </li>
        {/each}
      </ol>
    </div>
  {/if}

  {#if report.risks.length > 0 || report.questions.length > 0 || hits.length > 0}
    <details>
      <summary>Risiken, offene Fragen und Wissen</summary>
      {#if report.risks.length > 0}
        <h3>Risiken</h3>
        <ul>{#each report.risks as r}<li>{r}</li>{/each}</ul>
      {/if}
      {#if report.questions.length > 0}
        <h3>Offene Fragen (der Agent entscheidet mit Vorschlag)</h3>
        <ul>{#each report.questions as q}<li>{q}</li>{/each}</ul>
      {/if}
      {#if hits.length > 0}
        <h3>Aus dem Ludmanager</h3>
        <ul>{#each hits as h}<li><span class="name">{h.title}</span> <span class="ui-muted why">{h.snippet}</span></li>{/each}</ul>
      {/if}
    </details>
  {/if}
</section>

<style>
  .result { display: flex; flex-direction: column; gap: 12px; margin-top: 16px; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .label { font-size: 12px; }
  h2 { font-size: 15px; margin: 2px 0 0; }
  h3 { font-size: 12px; font-weight: 600; text-transform: none; color: #52525b; margin: 0 0 6px; }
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
  summary { cursor: pointer; color: #52525b; }
  code { font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    h3, summary { color: #a1a1aa; }
    .subtasks li::before { background: #27272a; }
  }
</style>
