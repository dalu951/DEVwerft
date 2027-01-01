<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import ExplainChoice from "#lib/components/ExplainChoice.svelte";
  import type { Asker } from "#lib/explain.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  // Freigabe oder Frage eines laufenden Agenten (ADR-0026). Wird am Desktop
  // (Sitzungen) und im Begleiter auf dem Handy gleich verwendet.
  import { approvalTitle, type Answer, type SessionEvent } from "#lib/harness";

  type Request = Extract<SessionEvent, { kind: "approval" } | { kind: "question" }>;

  let {
    request,
    answered = null,
    onanswer,
    compact = false,
    asker = null,
  }: {
    request: Request;
    /** Zusammenfassung, sobald beantwortet (hier oder auf dem anderen Gerät). */
    answered?: string | null;
    onanswer: (answer: Answer) => Promise<void>;
    /** Größere Schaltflächen für das Handy. */
    compact?: boolean;
    /** Wer Fragen in einfachen Worten erklären kann. */
    asker?: Asker | null;
  } = $props();

  const uid = $props.id();
  let busy = $state(false);
  let error = $state<string | null>(null);
  let noteOpen = $state(false);
  let note = $state("");
  // Frage → gewählte Antworten bzw. eigener Text.
  let picked = $state<Record<string, string[]>>({});
  let own = $state<Record<string, string>>({});

  const questions = $derived(request.kind === "question" ? request.questions : []);

  function answerFor(question: string): string {
    const text = own[question]?.trim();
    if (text) return text;
    return (picked[question] ?? []).join(", ");
  }

  const complete = $derived(questions.length > 0 && questions.every((q) => answerFor(q.question) !== ""));

  function toggle(question: string, label: string, multi: boolean) {
    const current = picked[question] ?? [];
    if (multi) {
      picked[question] = current.includes(label) ? current.filter((l) => l !== label) : [...current, label];
    } else {
      picked[question] = [label];
      own[question] = "";
    }
  }

  async function send(answer: Answer) {
    busy = true;
    error = null;
    try {
      await onanswer(answer);
    } catch (err) {
      error = String(err).replace(/^Error: /, "");
    } finally {
      busy = false;
    }
  }

  function submitQuestions() {
    const answers: Record<string, string> = {};
    for (const q of questions) answers[q.question] = answerFor(q.question);
    send({ kind: "choose", answers });
  }
</script>

{#if answered !== null}
  <div class={["done", { compact }]}>
    <span class="tick" aria-hidden="true">✓</span>
    <span>
      <strong>{request.kind === "approval" ? approvalTitle(request.tool).replace(/\?$/, "") : t("req.question")}</strong>
      <span class="muted"><Pointed text={said(answered)} /></span>
    </span>
  </div>
{:else}
  <section class={["req", { compact }]} aria-label={t("req.needsYouLabel")}>
    <div class="tag">{t("req.needsYou")}</div>
    {#if request.kind === "approval"}
      <h3>{approvalTitle(request.tool)}</h3>
      {#if request.reason}<p class="muted"><Pointed text={said(request.reason)} /></p>{/if}
      {#if request.detail}<pre class={{ plan: request.tool === "ExitPlanMode" }}>{request.detail}</pre>{/if}
      {#if noteOpen}
        {#snippet reason()}<textarea rows="2" placeholder={t("req.notePlaceholder")} bind:value={note}></textarea>{/snippet}
        <!-- Auf dem Handy diktiert man mit der Tastatur des Geräts. -->
        {#if compact}{@render reason()}{:else}<Dictate bind:value={note} disabled={busy}>{@render reason()}</Dictate>{/if}
      {/if}
      <div class="actions">
        <button class="primary" disabled={busy} onclick={() => send({ kind: "allow" })}>{t("req.allow")}</button>
        <button class="secondary" disabled={busy} onclick={() => send({ kind: "deny", message: note.trim() || null })}>
          {noteOpen && note.trim() ? t("req.denyWithNote") : t("req.deny")}
        </button>
        {#if !noteOpen}
          <button class="link" onclick={() => (noteOpen = true)}>{t("req.addNote")}</button>
        {/if}
      </div>
    {:else}
      {#each questions as q, i (q.question)}
        <fieldset aria-labelledby="{uid}-{i}">
          <ExplainChoice choice={q} by={asker} nr={i} large={compact}>
            <div class="ask">
              {#if q.header}<span class="chip">{q.header}</span>{/if}
              <span id="{uid}-{i}">{q.question}</span>
            </div>
          </ExplainChoice>
          <div class="options">
            {#each q.options as option (option.label)}
              {const on = $derived((picked[q.question] ?? []).includes(option.label) && !own[q.question]?.trim())}
              <button class={["option", { on }]} aria-pressed={on} onclick={() => toggle(q.question, option.label, q.multiSelect)}>
                <span class={["mark", { multi: q.multiSelect }]} aria-hidden="true"></span>
                <span class="text">
                  <strong>{option.label}</strong>
                  {#if option.description}<span class="muted">{option.description}</span>{/if}
                </span>
              </button>
            {/each}
          </div>
          <input type="text" placeholder={t("req.own")} aria-label={t("req.ownLabel", { question: q.question })} bind:value={own[q.question]} />
        </fieldset>
      {/each}
      <div class="actions">
        <button class="primary" disabled={busy || !complete} onclick={submitQuestions}>{t("req.answer")}</button>
        <button class="secondary" disabled={busy} onclick={() => send({ kind: "deny" })}>{t("req.letDecide")}</button>
      </div>
    {/if}
    {#if error}<p class="err" role="alert"><Pointed text={error} /></p>{/if}
  </section>
{/if}

<style>
  .req { display: grid; gap: 10px; padding: 14px 16px; border-radius: 12px; border: 1px solid #fcd34d; background: #fffbeb; }
  .tag { justify-self: start; font-size: 11px; font-weight: 600; padding: 2px 8px; border-radius: 999px; background: #fef3c7; color: #92400e; }
  h3 { margin: 0; font-size: 15px; }
  p { margin: 0; }
  .muted { color: var(--text-muted); font-size: 12.5px; }
  pre { margin: 0; padding: 10px 12px; border-radius: 8px; background: #fff; border: 1px solid #f4f4f5; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; white-space: pre-wrap; word-break: break-word; max-height: 220px; overflow: auto; }
  pre.plan { font-family: inherit; font-size: 13px; line-height: 1.5; }
  .actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-size: 12.5px; }
  fieldset { border: 0; margin: 0; padding: 0; display: grid; gap: 8px; }
  .ask { display: flex; align-items: center; gap: 8px; font-weight: 600; }
  .chip { font-size: 11px; font-weight: 600; padding: 1px 8px; border-radius: 999px; background: var(--neutral-bg); color: var(--text-soft); }
  .options { display: grid; gap: 6px; }
  .option { all: unset; box-sizing: border-box; display: flex; gap: 10px; align-items: flex-start; padding: 8px 12px; border-radius: 10px; background: #fff; border: 1px solid #e4e4e7; cursor: pointer; }
  .option.on { border-color: #18181b; box-shadow: 0 0 0 1px #18181b; }
  .option .text { display: grid; gap: 2px; }
  .mark { flex: none; width: 14px; height: 14px; margin-top: 2px; border-radius: 50%; border: 1.5px solid #a1a1aa; box-sizing: border-box; }
  .mark.multi { border-radius: 4px; }
  .option.on .mark { border: 4px solid #18181b; }
  .err { color: var(--err-fg); font-size: 12.5px; }
  .done { display: flex; gap: 8px; align-items: baseline; font-size: 13px; padding: 4px 10px; border-left: 2px solid #86efac; }
  .tick { color: var(--ok-fg); }
  .done .muted { margin-left: 4px; }
  .compact .actions button { flex: 1 1 100%; padding: 12px; border-radius: 999px; font-size: 15px; }
  .compact .actions .link { flex-basis: 100%; text-align: center; padding: 4px; }
  .compact .option { padding: 12px 14px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .req { background: #1c1408; border-color: #78350f; }
    :global(:root:not([data-theme="light"])) .tag { background: #422006; color: #fde68a; }
    :global(:root:not([data-theme="light"])) pre, :global(:root:not([data-theme="light"])) .option { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .chip { background: #27272a; color: #d4d4d8; }
    :global(:root:not([data-theme="light"])) .option.on { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
    :global(:root:not([data-theme="light"])) .option.on .mark { border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .done { border-color: #166534; }
  }
  :global(:root[data-theme="dark"]) .req { background: #1c1408; border-color: #78350f; }
  :global(:root[data-theme="dark"]) .tag { background: #422006; color: #fde68a; }
  :global(:root[data-theme="dark"]) pre, :global(:root[data-theme="dark"]) .option { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .chip { background: #27272a; color: #d4d4d8; }
  :global(:root[data-theme="dark"]) .option.on { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
  :global(:root[data-theme="dark"]) .option.on .mark { border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .done { border-color: #166534; }
</style>
