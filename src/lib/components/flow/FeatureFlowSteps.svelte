<script lang="ts">
  import type { Snippet } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import AlarmList from "#lib/components/proof/AlarmList.svelte";
  import ProofResult from "#lib/components/proof/ProofResult.svelte";
  import { PHASES, type FlowView } from "#lib/flow";
  import { t, said } from "#lib/i18n/index.svelte";
  import type { Alarm, ProofState } from "#lib/proof.svelte";
  import { RESEARCH_STEPS, stepHint, stepTitle, type ResearchView } from "#lib/research";

  // Schrittlisten und Fortschrittsanzeige für Forschung und den eigentlichen Feature-Ablauf.
  let {
    stage,
    research,
    researchActivity,
    view,
    plan,
    alarms,
    proof,
    middle,
  }: {
    stage: "research" | "flow";
    research: ResearchView;
    researchActivity: string | null;
    view: FlowView;
    plan: string | null;
    alarms: Alarm[];
    proof: ProofState | null;
    middle?: Snippet;
  } = $props();

  const researchRows = $derived(RESEARCH_STEPS.map((id) => ({ id, step: research[id] })));
  const phaseRows = $derived(PHASES.map((phase) => ({ phase, state: view[phase.id] })));
</script>

{#if stage === "research"}
  <ol class="steps" aria-live="polite" aria-label={t("research.badge")}>
    {#each researchRows as { id, step } (id)}
      <li class={["step", step.state]}>
        <span class="dot" aria-hidden="true">
          {#if step.state === "done"}✓{:else if step.state === "failed"}✕{:else if step.state === "skipped"}–{:else if step.state === "running"}<span class="spin"></span>{/if}
        </span>
        <div class="body">
          <div class="title"><strong>{stepTitle(id)}</strong></div>
          {#if step.detail}
            <p class={["detail", step.state === "failed" && "err"]}><Pointed text={said(step.detail)} /></p>
          {:else if step.state === "waiting"}
            <p class="detail ui-muted">{stepHint(id)}</p>
          {/if}
          {#if step.state === "running" && id === "explore" && researchActivity}
            <p class="activity ui-muted">{researchActivity}</p>
          {/if}
        </div>
      </li>
    {/each}
  </ol>
{/if}

{#if middle}
  {@render middle()}
{/if}

{#if stage === "flow"}
  <ol class="steps" aria-live="polite">
    {#each phaseRows as { phase, state } (phase.id)}
      <li class={["step", state.state]}>
        <span class="dot" aria-hidden="true">
          {#if state.state === "done"}✓{:else if state.state === "failed"}✕{:else if state.state === "running"}<span class="spin"></span>{/if}
        </span>
        <div class="body">
          <div class="title">
            <strong>{phase.title}</strong>
            {#if state.round > 1}<span class="ui-badge ui-warn">{t("flow.round", { n: state.round })}</span>{/if}
          </div>
          {#if state.detail}
            <p class={["detail", state.state === "failed" && "err"]}><Pointed text={said(state.detail)} /></p>
          {:else if state.state === "waiting"}
            <p class="detail ui-muted">{phase.hint}</p>
          {/if}
          {#if state.state === "running" && state.activity}
            <p class="activity ui-muted">{state.activity}</p>
          {/if}
          {#if state.checks.length > 0}
            <div class="checks">
              {#each state.checks as c (c.name)}
                <span class="ui-badge {c.outcome === 'passed' ? 'ui-ok' : c.outcome === 'failed' || c.outcome === 'timed-out' ? (phase.id === 'tests' ? 'ui-warn' : 'ui-err') : 'ui-neutral'}">
                  {c.name}{c.outcome === "unavailable"
                    ? ` · ${t("flow.unavailable")}`
                    : c.outcome === "timed-out" ? ` · ${t("flow.timedOut")}` : ""}
                </span>
              {/each}
            </div>
          {/if}
          {#if phase.id === "plan" && plan}
            <details>
              <summary>{t("flow.showPlan")}</summary>
              <pre>{plan}</pre>
            </details>
          {/if}
        </div>
      </li>
    {/each}
  </ol>
  <AlarmList items={alarms} />
  {#if proof}
    <section class="ui-card probe" aria-label={t("proof.title")}><ProofResult state={proof} /></section>
  {/if}
{/if}

<style>
  p { margin: 0; }
  .steps { list-style: none; padding: 0; margin: 18px 0; display: flex; flex-direction: column; }
  .step { display: flex; gap: 14px; position: relative; padding-bottom: 18px; }
  .step:not(:last-child)::before {
    content: "";
    position: absolute;
    left: 11px;
    top: 26px;
    bottom: 2px;
    width: 2px;
    background: var(--border);
  }
  .step.done:not(:last-child)::before { background: var(--ok-fg); }
  .step.skipped { opacity: 0.7; }
  .step.waiting { opacity: 0.55; }
  .dot {
    flex: none;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    font-size: 12px;
    border: 2px solid var(--border);
    background: var(--surface);
    box-sizing: border-box;
  }
  .step.done .dot { background: var(--ok-bg); border-color: var(--ok-fg); color: var(--ok-fg); }
  .step.failed .dot { background: var(--err-bg); border-color: var(--err-fg); color: var(--err-fg); }
  .step.running .dot { border-color: var(--text); }
  .spin {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 2px solid var(--text);
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  .body { min-width: 0; flex: 1; padding-top: 2px; }
  .title { display: flex; align-items: center; gap: 8px; }
  .detail { font-size: 13px; margin-top: 2px; color: var(--text-soft); }
  .detail.err { color: var(--err-fg); }
  .activity { font-size: 12px; margin-top: 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .activity::before {
    content: "";
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-right: 7px;
    border-radius: 50%;
    background: currentColor;
    vertical-align: middle;
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse { 50% { opacity: 0.45; } }
  .checks { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 6px; }
  details { margin-top: 6px; font-size: 13px; }
  summary { cursor: pointer; color: var(--text-soft); }
  pre {
    white-space: pre-wrap;
    font: inherit;
    line-height: 1.5;
    background: var(--bg);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 10px 12px;
    margin: 6px 0 0;
    max-height: 260px;
    overflow: auto;
  }
  .probe { margin-bottom: 12px; }
</style>
