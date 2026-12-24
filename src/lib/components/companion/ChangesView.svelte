<script lang="ts">
  import type { ChangeDetail, ChangeList, Checks } from "#lib/changes";
  import { companion } from "#lib/companion";
  import { t, said } from "#lib/i18n/index.svelte";
  import { ciLabel } from "#lib/projects.svelte";

  // Was sich geändert hat, offene Pull Requests und die CI. Nur zum Lesen (ADR-0078).
  let { project }: { project: string } = $props();

  let round = $state(0);
  let opened = $state<Record<string, boolean>>({});

  const list = $derived((void round, companion.ask<ChangeList>({ what: "changes", project })));
  const checks = $derived((void round, companion.ask<Checks>({ what: "checks", project })));

  const load = (key: string) => companion.ask<ChangeDetail>({ what: "change", project, key });
  const reason = (err: unknown) => String(err).replace(/^Error: /, "");

  function refresh() {
    opened = {};
    round += 1;
    // Ist es inzwischen abgeschaltet, sagt das die Seite selbst.
    companion.projects().catch(() => {});
  }
</script>

<button class="secondary refresh" onclick={refresh}>{t("common.refresh")}</button>

{#await checks}
  <p class="muted small">{t("common.loading")}</p>
{:then c}
  <section class="card">
    <h2>{c.branch ? t("mobile.ciOf", { branch: c.branch }) : "CI"}</h2>
    <p>
      {#if c.ci}<span class="state {c.ci.state}">{ciLabel[c.ci.state]}</span>{:else if !c.problem}<span class="muted small">{t("mobile.ciUnknown")}</span>{/if}
    </p>
    {#if c.problem}<p class="muted small">{said(c.problem)}</p>{/if}
    {#if c.fixing}<p class="small">{t("mobile.fixing")}</p>{:else if c.hold}<p class="muted small">{said(c.hold)}</p>{/if}
    {#each c.failures as failed, i (i)}
      {#if failed.excerpt}
        <details>
          <summary>✕ {failed.name}</summary>
          <pre aria-label={t("mobile.log")}>{failed.excerpt}</pre>
        </details>
      {:else}
        <p>✕ {failed.name}</p>
      {/if}
    {/each}
  </section>

  {#if !c.problem || c.pulls.length}
    <section class="card">
      <h2>{t("mobile.pulls")}</h2>
      <ul>
        {#each c.pulls as pull (pull.number)}
          <li>
            <strong>#{pull.number} {pull.title}</strong>
            <span class="muted small">{[pull.author, `${pull.head} → ${pull.base}`, pull.draft && t("mobile.draft")].filter(Boolean).join(" · ")}</span>
            {#if pull.ci && pull.ci !== "none"}<span class="state {pull.ci}">{ciLabel[pull.ci]}</span>{/if}
          </li>
        {:else}
          <li class="muted small">{t("mobile.noPulls")}</li>
        {/each}
      </ul>
      {#if c.total > c.pulls.length}<p class="muted small">{t("mobile.morePulls", { count: c.total - c.pulls.length })}</p>{/if}
    </section>
  {/if}
{:catch err}
  <p class="notice error" role="alert">{reason(err)}</p>
{/await}

{#await list then changes}
  <section class="card">
    <h2>{t("mobile.files")}</h2>
    {#each changes.files as file (file.key)}
      <details bind:open={opened[file.key]}>
        <summary>
          <span class="path">{file.path}</span>
          <span class="small muted">
            {[t(`hunks.change.${file.change === "type-change" ? "typeChange" : file.change}`), file.accepted && t("mobile.accepted")].filter(Boolean).join(" · ")}
          </span>
          <span class="small"><span class="plus">+{file.added}</span> <span class="minus">−{file.removed}</span></span>
        </summary>
        {#if file.withheld}
          <p class="muted small">{t("mobile.withheld")}</p>
        {:else if file.binary}
          <p class="muted small">{t("mobile.binary")}</p>
        {:else if opened[file.key]}
          {#await load(file.key)}
            <p class="muted small">{t("common.loading")}</p>
          {:then detail}
            {#each detail.hunks as hunk (hunk.id)}
              <p class="muted small at">{t("hunks.line", { line: hunk.new_start })}</p>
              <!-- Mit Tastatur schiebbar, weil Zeilen breiter sind als das Handy. -->
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <div class="code" tabindex="0" role="region" aria-label={t("hunks.changesIn", { path: file.path })}>
                <div>
                  {#each hunk.lines as line, i (i)}
                    <span class={line.kind}>{line.kind === "added" ? "+" : line.kind === "removed" ? "−" : " "} {line.text}</span>
                  {/each}
                </div>
              </div>
            {/each}
            {#if detail.cut}<p class="muted small">{t("mobile.cut")}</p>{/if}
          {:catch err}
            <p class="notice error" role="alert">{reason(err)}</p>
          {/await}
        {/if}
      </details>
    {:else}
      <p class="muted small">{t("mobile.noChanges")}</p>
    {/each}
    {#if changes.total > changes.files.length}
      <p class="muted small">{t("mobile.moreFiles", { count: changes.total - changes.files.length })}</p>
    {/if}
  </section>
{:catch err}
  <p class="notice error" role="alert">{reason(err)}</p>
{/await}

<style>
  .refresh { min-height: 40px; margin-bottom: 14px; }
  .card { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; margin-bottom: 14px; padding: 16px; }
  h2 { font-size: 15px; margin: 0; overflow-wrap: anywhere; }
  p { margin: 0; overflow-wrap: anywhere; }
  .small { font-size: 12.5px; line-height: 1.5; }
  .state { justify-self: start; display: inline-block; padding: 2px 10px; border-radius: 999px; font-size: 12.5px; background: var(--border-subtle); }
  .state.success { background: var(--ok-bg); color: var(--ok-fg); }
  .state.failure { background: var(--err-bg); color: var(--err-fg); }
  ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 12px; }
  ul li { display: grid; gap: 3px; overflow-wrap: anywhere; }
  details { border-top: 1px solid var(--border-subtle); padding: 6px 0; }
  summary { min-height: 40px; display: grid; align-content: center; cursor: pointer; }
  .path { font-weight: 600; font-size: 14px; overflow-wrap: anywhere; }
  .plus { color: var(--ok-fg); }
  .minus { color: var(--err-fg); }
  .at { margin: 8px 0 4px; }
  pre, .code { margin: 6px 0; overflow-x: auto; border: 1px solid var(--border-subtle); border-radius: 8px; font: 12px/1.6 ui-monospace, monospace; }
  pre { max-height: 50vh; padding: 10px; }
  .code > div { width: max-content; min-width: 100%; }
  .code span { display: block; padding: 0 10px; white-space: pre; }
  .code .added { background: var(--ok-bg); color: var(--ok-fg); }
  .code .removed { background: var(--err-bg); color: var(--err-fg); }
</style>
