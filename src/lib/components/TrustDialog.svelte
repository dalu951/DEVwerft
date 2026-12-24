<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { untrack } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { diffLineClass } from "#lib/git";
  import { t } from "#lib/i18n/index.svelte";
  import { isGuide, trustApi, trustQuestion, type OpenPart, type TrustDetail } from "#lib/trust.svelte";

  // Zeigt, was Agenten von selbst ausführen könnten, und fragt nach der
  // Freigabe (ADR-0051). Inhalte erscheinen nur als Text, nie als HTML.
  const report = $derived(trustQuestion.report);
  const known = $derived((report?.approved.length ?? 0) > 0 || (report?.open.some((p) => p.changed) ?? false));
  const active = $derived(report?.open.filter((p) => !isGuide(p)) ?? []);
  const guides = $derived(report?.open.filter(isGuide) ?? []);

  let details = $state<Record<string, TrustDetail | string>>({});
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    const changed = report?.open.filter((part) => part.changed) ?? [];
    // `show` liest `details`, ohne `untrack` liefe der Effekt endlos.
    untrack(() => {
      details = {};
      error = null;
      // Änderungen stehen gleich offen da, niemand soll sie übersehen.
      for (const part of changed) void show(part);
    });
  });

  /** Ohne die Kopfzeilen von Git, der Pfad steht schon darüber. */
  const diffBody = (diff: string) => diff.slice(Math.max(diff.indexOf("\n@@") + 1, 0)).trimEnd().split("\n");
  const key = (part: OpenPart) => `${part.path}@${part.hash}`;

  async function show(part: OpenPart) {
    const project = trustQuestion.project;
    if (!project || details[key(part)]) return;
    try {
      const detail = await trustApi.detail(project, part.path);
      details[key(part)] = detail.hash === part.hash ? detail : t("trust.moved");
    } catch (err) {
      details[key(part)] = String(err);
    }
  }

  async function approve() {
    busy = true;
    error = null;
    try {
      await trustQuestion.approve();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet item(part: OpenPart)}
  <li>
    <div class="line">
      <code class="path">{part.path}</code>
      <span class="ui-badge {part.changed ? 'ui-warn' : 'ui-neutral'}">{t(part.changed ? "trust.changed" : "trust.new")}</span>
    </div>
    <p class="ui-muted small">
      {t(`trust.kind.${part.kind}`)}{#if part.kind === "plugin" || part.kind === "server"}. {t("trust.ignoresFreedom")}{/if}
    </p>
    {#if part.hidden}<p class="ui-badge ui-err wrap">{t("trust.hidden")}</p>{/if}
    {#if part.runs.length}
      <p class="small">{t("trust.runs")}</p>
      <ul class="runs">{#each part.runs as run (run)}<li><code>{run}</code></li>{/each}</ul>
    {/if}
    <details open={part.changed} ontoggle={(e) => e.currentTarget.open && show(part)}>
      <summary>{t(part.changed ? "trust.showDiff" : "trust.showText")}</summary>
      {#if details[key(part)] === undefined}
        <p class="ui-muted small">{t("common.loading")}</p>
      {:else}
        {@const detail = details[key(part)]}
        {#if typeof detail === "string"}
          <p class="small">{detail}</p>
        {:else if detail.diff}
          <pre>{#each diffBody(detail.diff) as text, i (i)}<span class={diffLineClass(text)}>{text || " "}</span>{/each}</pre>
        {:else if detail.text !== null}
          <pre>{detail.text}</pre>
        {:else}
          <p class="small">{t("trust.noText")}</p>
        {/if}
      {/if}
    </details>
  </li>
{/snippet}

<Dialog
  open={report !== null}
  wide
  label={t(known ? "trust.titleChanged" : "trust.title")}
  onClose={() => trustQuestion.answer(false)}
>
  <h2>{t(known ? "trust.titleChanged" : "trust.title")}</h2>
  <p>{t(known ? "trust.introChanged" : "trust.intro")}</p>
  {#if active.length}
    <ul class="parts">{#each active as part (part.path)}{@render item(part)}{/each}</ul>
  {/if}
  {#if guides.length}
    <details open={guides.length <= 3 || guides.some((p) => p.hidden)}>
      <summary>{t("trust.guides", { count: guides.length })}</summary>
      <ul class="parts">{#each guides as part (part.path)}{@render item(part)}{/each}</ul>
    </details>
  {/if}
  {#if error}<p class="ui-badge ui-err wrap" role="alert"><Pointed text={error} /></p>{/if}
  <div class="actions">
    <button class="ui-btn primary" onclick={() => trustQuestion.answer(false)}>{t("trust.decline")}</button>
    <button class="ui-btn" onclick={approve} disabled={busy}>{t("trust.approve")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 16px; margin: 0 0 8px; }
  p { margin: 0 0 8px; line-height: 1.55; }
  .small { font-size: 13px; margin: 2px 0; }
  .parts { list-style: none; margin: 12px 0; padding: 0; display: grid; gap: 10px; }
  .parts > li { border: 1px solid var(--border); border-radius: 10px; padding: 10px 12px; }
  .line { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .path { font-weight: 600; }
  code { overflow-wrap: anywhere; font-size: 13px; }
  .runs { margin: 2px 0 6px; padding-left: 18px; }
  .wrap { white-space: normal; border-radius: 8px; }
  summary { cursor: pointer; font-size: 13px; }
  pre { margin: 6px 0 0; padding: 8px 10px; border: 1px solid var(--border); border-radius: 8px; font-size: 12px; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 260px; overflow: auto; }
  pre span { display: block; }
  pre .add { background: var(--ok-bg); color: var(--ok-fg); }
  pre .del { background: var(--err-bg); color: var(--err-fg); }
  pre .hunk { color: var(--text-muted); }
  .actions { display: flex; gap: 10px; flex-wrap: wrap; margin-top: 14px; }
</style>
