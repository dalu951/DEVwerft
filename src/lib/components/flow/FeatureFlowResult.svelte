<script lang="ts">
  import ResumeCard from "#lib/components/ResumeCard.svelte";
  import { PHASES, type FlowResult, type FlowSummary } from "#lib/flow";
  import type { HarnessInfo } from "#lib/harness";
  import { t, said } from "#lib/i18n/index.svelte";

  // Ergebnis-, Unterbrechungs- und Aktionsbereich unterhalb der Schrittliste.
  let {
    result,
    viewing,
    shown,
    resumable,
    queueLength,
    harnesses,
    workdir,
    stopping,
    flowId,
    onRetry,
    onResume,
    onOverview,
    onReset,
    onStop,
  }: {
    result: FlowResult | null;
    viewing: FlowSummary | null;
    shown: FlowSummary | null;
    resumable: boolean;
    queueLength: number;
    harnesses: HarnessInfo[] | null;
    workdir: string;
    stopping: boolean;
    flowId: number | null;
    onRetry: (summary: FlowSummary) => void;
    onResume: (summary: FlowSummary) => void;
    onOverview: () => void;
    onReset: () => void;
    onStop: () => void;
  } = $props();

  let copied = $state(false);
  const resumeFlow = $derived(resumable ? shown : null);

  async function copy(text: string) {
    await navigator.clipboard?.writeText(text);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }
</script>

{#snippet carryOn()}
  {#if resumeFlow}
    <ResumeCard
      work="flow"
      id={resumeFlow.id}
      agent={harnesses?.find((h) => h.kind === resumeFlow.harness)}
      project={workdir}
      limit={resumeFlow.limit}
      phase={PHASES.find((p) => p.id === resumeFlow.resume)?.title}
      setup={{ autonomy: resumeFlow.autonomy, ask: false }}
      onnow={() => onResume(resumeFlow)}
    />
  {/if}
{/snippet}

{#if result}
  <section class={["result ui-card", !result.success && "bad"]}>
    <h2>
      {result.success
        ? queueLength > 1
          ? t("research.allDone", { count: queueLength })
          : t("flow.success")
        : t("flow.halted")}
    </h2>
    <p class="summary">{(result.success ? result.summary : said(result.summary)) || t("sessions.noSummary")}</p>
    <dl>
      {#if result.branch}<dt>Branch</dt><dd><code>{result.branch}</code></dd>{/if}
      {#if result.commit}<dt>Commit</dt><dd><code>{result.commit.slice(0, 7)}</code></dd>{/if}
      {#if result.pr_url}
        <dt>Pull Request</dt>
        <dd>
          <code>{result.pr_url}</code>
          <button class="ui-btn small" onclick={() => copy(result!.pr_url!)}>
            {copied ? t("common.copied") : t("flow.copy")}
          </button>
        </dd>
      {/if}
    </dl>
    <div class="actions">
      {#if viewing}
        {#if !result.success}
          <button class="ui-btn" onclick={() => onRetry(viewing)}>{t("flow.retry")}</button>
        {/if}
        <button class={["ui-btn", !resumable && "primary"]} onclick={onOverview}>{t("flow.toOverview")}</button>
      {:else}
        <button class={["ui-btn", !resumable && "primary"]} onclick={onReset}>
          {result.success ? t("flow.next") : t("flow.backToInput")}
        </button>
      {/if}
    </div>
  </section>
  {@render carryOn()}
{:else if viewing}
  <section class="result ui-card bad">
    <h2>{t("flow.interrupted")}</h2>
    <p class="ui-muted">{t("flow.interruptedHint")}</p>
    <div class="actions">
      <button class="ui-btn" onclick={() => onRetry(viewing)}>{t("flow.retry")}</button>
      <button class={["ui-btn", !resumable && "primary"]} onclick={onOverview}>{t("flow.toOverview")}</button>
    </div>
  </section>
  {@render carryOn()}
{:else}
  <div class="actions">
    <button class="ui-btn" onclick={onOverview} title={t("flow.allRunsHint")}>{t("flow.allRuns")}</button>
    <button class="ui-btn danger" onclick={onStop} disabled={stopping || flowId === null}>
      {stopping ? t("flow.stopping") : t("sessions.stop")}
    </button>
  </div>
{/if}

<style>
  h2 { font-size: 15px; margin: 0 0 6px; }
  p { margin: 0; }
  .result { display: flex; flex-direction: column; gap: 10px; }
  .result.bad { border-color: var(--err-fg); }
  .summary { white-space: pre-wrap; line-height: 1.5; max-height: 220px; overflow: auto; }
  dl { display: grid; grid-template-columns: max-content 1fr; gap: 6px 14px; margin: 0; font-size: 13px; }
  dt { color: var(--text-muted); }
  dd { margin: 0; display: flex; gap: 8px; align-items: center; min-width: 0; }
  dd code { overflow: hidden; text-overflow: ellipsis; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 4px; }
  .ui-btn.small { padding: 2px 8px; font-size: 12px; }
</style>
