<script lang="ts">
  import { tick } from "svelte";
  import {
    agentHelps,
    daysText,
    monthDayText,
    parseClock,
    questionText,
    templateForm,
    TEMPLATES,
    timeText,
    wordsApi,
    type Answers,
    type Reading,
  } from "#lib/automationWords";
  import { LAST_DAY, predecessors, triggerForm, usable, type Automation, type CiResult, type Form, type ProductChange } from "#lib/automations";
  import Weekdays from "#lib/components/automations/Weekdays.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import type { HarnessInfo } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";

  // Eine Automation in einem Satz beschreiben (ADR-0121). Hier wird nichts gespeichert: Am Ende
  // steht das ausgefüllte Formular mit den nächsten Terminen.
  let {
    project,
    harnesses,
    all = [],
    onReady,
    onCancel = null,
  }: {
    project: string;
    harnesses: HarnessInfo[];
    /** Alle Automationen des Projekts, auf die sich warten lässt. */
    all?: Automation[];
    /** `understood` ist falsch, wenn der Mensch alles selbst einstellen will. */
    onReady: (start: Partial<Form>, understood: boolean) => void;
    onCancel?: (() => void) | null;
  } = $props();

  const RESULTS: CiResult[] = ["red", "green", "any"];
  const CHANGES: ProductChange[] = ["down", "up", "any"];
  const MONTH_DAYS = Array.from({ length: LAST_DAY }, (_, i) => i + 1);

  let sentence = $state("");
  let answers = $state<Answers>({});
  /** Was DEVwerft las, und in welchem Satz. Wer weiterschreibt, bekommt keine alte Frage. */
  let last = $state<{ sentence: string; reading: Reading } | null>(null);
  let busy = $state<"reading" | "asking" | null>(null);
  let error = $state<string | null>(null);
  let days = $state<number[]>([]);
  let time = $state("");
  let monthDay = $state(1);
  let box = $state<HTMLElement | null>(null);

  const question = $derived(last?.sentence === sentence && last.reading.state === "question" ? last.reading : null);
  const before = $derived(predecessors(all, null));
  const agent = $derived(usable(harnesses)[0]);

  async function read(more: Answers) {
    const asked = sentence;
    // Antworten gelten nur für den Satz, zu dem sie gegeben wurden.
    const known: Answers = last?.sentence === asked ? { ...answers, ...more } : more;
    const reading = await wordsApi.read(asked, known);
    if (asked !== sentence) return;
    answers = known;
    if (reading.state === "understood") {
      onReady({ ...triggerForm(reading.trigger), task: reading.task }, true);
      return;
    }
    last = { sentence: asked, reading };
    days = [];
    time = "";
    monthDay = 1;
    await tick();
    box?.focus();
  }

  async function run(what: "reading" | "asking", work: () => Promise<void>) {
    busy = what;
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  const answer = (more: Answers) => run("reading", () => read(more));

  function submit(event: SubmitEvent) {
    event.preventDefault();
    answer({});
  }

  function askAgent() {
    if (!agent) return;
    const [kind, asked] = [agent.kind, sentence];
    run("asking", async () => {
      const found = await wordsApi.ask(project, kind, asked);
      if (asked === sentence) await read(found);
    });
  }
</script>

<section class="card words" aria-labelledby="automation-words-title">
  <h2 id="automation-words-title">{t("automations.new")}</h2>
  <form onsubmit={submit}>
    <label class="name" for="automation-words">{t("automations.words")}</label>
    <Dictate bind:value={sentence} disabled={busy !== null}>
      <textarea id="automation-words" rows="3" maxlength="8000" bind:value={sentence} placeholder={t("automations.wordsHint")} disabled={busy !== null} required></textarea>
    </Dictate>
    <div class="line">
      <button class="primary" type="submit" disabled={busy !== null || !sentence.trim()}>{t("automations.next.step")}</button>
      <button class="secondary" type="button" disabled={busy !== null} onclick={() => onReady({ task: sentence.trim() }, false)}>{t("automations.manual")}</button>
      {#if onCancel}<button class="secondary" type="button" onclick={onCancel}>{t("automations.cancel")}</button>{/if}
    </div>
  </form>

  {#if question}
    <div class="question" role="group" aria-labelledby="automation-question" tabindex="-1" bind:this={box}>
      {#if question.known}<p class="known">{daysText(question.known)}</p>{/if}
      {#if question.known_day}<p class="known">{monthDayText(question.known_day)}</p>{/if}
      <p id="automation-question"><strong>{questionText(question)}</strong></p>
      {#if question.ask === "days"}
        <div class="line">
          {#each question.days as option (option.join())}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ days: option })}>{daysText(option)}</button>
          {/each}
          {#if question.why === "rhythm"}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ kind: "monthly" })}>{t("automations.kind.monthly")}</button>
          {/if}
        </div>
        <div class="line">
          <Weekdays bind:days />
          <button class="secondary" type="button" disabled={busy !== null || !days.length} onclick={() => answer({ days: [...days].sort() })}>{t("automations.take")}</button>
        </div>
      {:else if question.ask === "time"}
        <div class="line">
          {#each question.times as option (timeText(option))}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ time: option })}>{timeText(option)}</button>
          {/each}
        </div>
        <div class="line">
          <input type="time" bind:value={time} aria-label={t("automations.time")} />
          <button class="secondary" type="button" disabled={busy !== null || !parseClock(time)} onclick={() => answer({ time: parseClock(time) })}>{t("automations.take")}</button>
        </div>
      {:else if question.ask === "ci"}
        <div class="line">
          {#each RESULTS as result (result)}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ ci: result })}>{t(`automations.ci.${result}`)}</button>
          {/each}
        </div>
      {:else if question.ask === "month-day"}
        <div class="line">
          {#each question.month_days as option (option)}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ month_day: option })}>{monthDayText(option)}</button>
          {/each}
        </div>
        <div class="line">
          <select class="ui-input" bind:value={monthDay} aria-label={t("automations.monthDay")}>
            {#each MONTH_DAYS as day (day)}<option value={day}>{monthDayText(day)}</option>{/each}
          </select>
          <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ month_day: monthDay })}>{t("automations.take")}</button>
        </div>
      {:else if question.ask === "product"}
        <div class="line">
          {#each CHANGES as change (change)}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ product: change })}>{t(`automations.product.${change}`)}</button>
          {/each}
        </div>
      {:else if question.ask === "after"}
        <div class="line">
          {#each before as a (a.id)}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ after: a.id })}>{a.name}</button>
          {:else}
            <p>{t("automations.ask.afterNone")}</p>
          {/each}
        </div>
      {:else}
        <div class="line">
          {#each question.kinds as kind (kind)}
            <button class="secondary" type="button" disabled={busy !== null} onclick={() => answer({ kind })}>{t(`automations.kind.${kind}`)}</button>
          {/each}
        </div>
      {/if}
      {#if agent && agentHelps(question, answers)}
        <div class="line">
          <button class="secondary" type="button" disabled={busy !== null} onclick={askAgent}>{t("automations.askAgent", { agent: agent.label })}</button>
          <span class="muted">{t("automations.askAgentHint")}</span>
        </div>
      {/if}
    </div>
  {/if}
  {#if busy === "asking"}<p class="muted" role="status">{t("automations.asking", { agent: agent?.label ?? "" })}</p>{/if}
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

  <div class="templates" role="group" aria-label={t("automations.examples")}>
    <span class="muted">{t("automations.examples")}</span>
    {#each TEMPLATES as template (template.key)}
      <button class="secondary" type="button" onclick={() => onReady(templateForm(template), true)}>{t(`automations.example.${template.key}`)}</button>
    {/each}
  </div>
</section>

<style>
  .words, form { display: grid; gap: 12px; }
  .words { margin-bottom: 16px; }
  h2, p { margin: 0; }
  .name { font-weight: 600; }
  .line, .templates { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .templates { border-top: 1px solid var(--border-subtle); padding-top: 12px; }
  .question { display: grid; gap: 10px; border: 1px solid var(--border); border-radius: 10px; padding: 14px; background: var(--surface-muted); }
  .known { color: var(--text-muted); }
  .muted { font-size: 13px; }
  select { width: auto; }
  input[type="time"] { font: inherit; padding: 5px 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); color: inherit; }
</style>
