<script lang="ts">
  // Der einzige geplante Halt: Stimmt das Bild? Alles ist vorausgewählt, ein
  // Klick genügt.
  import { tick } from "svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import { AttachmentDraft, type Selection } from "#lib/attachments.svelte";
  import Attachments from "#lib/components/Attachments.svelte";
  import ForecastBox from "#lib/components/journey/ForecastBox.svelte";
  import TonightForm from "#lib/components/journey/TonightForm.svelte";
  import ExplainChoice from "#lib/components/ExplainChoice.svelte";
  import ThriftField from "#lib/components/journey/ThriftField.svelte";
  import type { Effort, Limit, Thrift } from "#lib/effort";
  import type { Asker } from "#lib/explain.svelte";
  import type { HarnessKind } from "#lib/harness";
  import type { TimeOfDay } from "#lib/journeyHours";
  import { t } from "#lib/i18n/index.svelte";
  import type { Liking } from "#lib/taste";
  import { withAnswers, type ProductPicture } from "#lib/journey";

  let {
    picture,
    busy,
    harness,
    asker = null,
    effort = null,
    large = false,
    thrift = "thorough",
    onThrift,
    taste = [],
    onWithout,
    existing = false,
    onConfirm,
    onRevise,
  }: {
    picture: ProductPicture;
    busy: boolean;
    /** Ohne ihn, am Handy, gibt es weder Anhänge noch „Heute Nacht“. */
    harness?: HarnessKind;
    /** Wer die Fragen einfach erklären kann. */
    asker?: Asker | null;
    /** Dauer und Kosten je Zahl der Funktionen. */
    effort?: Effort | null;
    /** Größere Flächen für das Handy. */
    large?: boolean;
    /** Vorlieben, die hier gelten (ADR-0146). */
    taste?: Liking[];
    /** Eine davon abschalten. Fehlt am Handy. */
    onWithout?: (id: string) => void;
    /** Übernommen: Die Funktionen gibt es schon, abzuwählen ist nichts. */
    existing?: boolean;
    thrift?: Thrift;
    /** Fehlt am Handy. */
    onThrift?: (thrift: Thrift) => void;
    onConfirm: (picture: ProductPicture, limit: Limit | null, tonight: TimeOfDay | null) => void;
    onRevise: (text: string, files: Selection | null) => void;
  } = $props();

  const uid = $props.id();
  let left = $state<string[]>([]);
  let answers = $state<Record<number, string>>({});
  /** Übersprungen: überall gilt die Empfehlung (ADR-0135). */
  let skipped = $state(false);
  const given = $derived(skipped ? {} : answers);
  let toggle = $state<HTMLButtonElement>();
  let changing = $state(false);
  let text = $state("");
  let night = $state(false);
  const attached = new AttachmentDraft();

  const kept = $derived(picture.features.filter((f) => !left.includes(f.title)));

  const forecast = $derived(effort?.choices[kept.length - 1] ?? null);
  /** `undefined`: In der Grenze steht keine brauchbare Zahl. */
  let limit = $state<Limit | null | undefined>(null);

  async function skip(all: boolean) {
    skipped = all;
    // Der Knopf wechselt den Platz, der Fokus geht mit.
    await tick();
    toggle?.focus();
  }

  function confirm(tonight: TimeOfDay | null = null) {
    const plain = $state.snapshot(picture) as ProductPicture;
    const chosen = {
      ...plain,
      features: plain.features.filter((f) => !left.includes(f.title)),
      later: [...plain.later, ...left],
      questions: plain.questions.map((q, i) => ({ ...q, answer: given[i] ?? q.options[q.recommended] })),
    };
    onConfirm(chosen, limit ?? null, tonight);
  }
</script>

<section class="ui-card picture" aria-labelledby="h-picture">
  <h2 id="h-picture">{picture.title}</h2>
  <p class="summary">{picture.summary}</p>

  <h3>{t("journey.picture.features")}</h3>
  <ul class="features">
    {#each picture.features as f (f.title)}
      {@const out = left.includes(f.title)}
      <li class:out>
        <span class="tick" aria-hidden="true">{out ? "–" : "✓"}</span>
        <span class="grow"><strong>{f.title}</strong>{#if f.detail}<small class="ui-muted">{f.detail}</small>{/if}</span>
        {#if out}
          <button class="link" onclick={() => (left = left.filter((n) => n !== f.title))}>{t("journey.picture.restore")}</button>
        {:else if !existing && kept.length > 1}
          <button class="link quiet" onclick={() => (left = [...left, f.title])} aria-label={t("journey.picture.remove", { name: f.title })}>✕</button>
        {/if}
      </li>
    {/each}
  </ul>

  {#if picture.questions.length}
    <h3>{t("journey.picture.questions")}</h3>
    {#if skipped}
      <p class="skipped">{t("journey.picture.skipped")} <button bind:this={toggle} class="link" onclick={() => skip(false)}>{t("journey.picture.unskip")}</button></p>
    {:else}
    {#each picture.questions as q, i (q.question)}
      <fieldset aria-labelledby="{uid}-{i}">
        <ExplainChoice choice={{ question: q.question, options: q.options.map((label) => ({ label })) }} by={asker} nr={i} {large}>
          <span id="{uid}-{i}">{q.question}</span>
        </ExplainChoice>
        <div class="choices">
          {#each q.options as option, n (option)}
            <label class="choice">
              <input
                type="radio"
                name="question-{i}"
                checked={(answers[i] ?? q.options[q.recommended]) === option}
                onchange={() => (answers[i] = option)}
              />
              {option}{#if n === q.recommended}<small class="ui-muted">{t("journey.picture.recommended")}</small>{/if}
            </label>
          {/each}
        </div>
      </fieldset>
    {/each}
    <button bind:this={toggle} class="ui-btn" onclick={() => skip(true)}>{t("journey.picture.skip")}</button>
    {/if}
  {/if}

  <dl>
    {#if picture.audience}<dt>{t("journey.picture.audience")}</dt><dd>{picture.audience}</dd>{/if}
    {#if picture.technology}<dt>{t("journey.picture.technology")}</dt><dd>{picture.technology}</dd>{/if}
    {#if picture.storage === "data" || picture.storage === "accounts"}
      <dt>{t("journey.picture.storage")}</dt><dd>{t(`journey.picture.storage.${picture.storage}`)}</dd>
    {/if}
    {#if picture.later.length}<dt>{t(existing ? "takeover.unfinished" : "journey.picture.later")}</dt><dd>{picture.later.join(", ")}</dd>{/if}
  </dl>

  {#if taste.length}
    <h3>{t("taste.here")}</h3>
    <ul class="taste">
      {#each taste as liking (liking.id)}
        <li>
          {liking.text}
          {#if onWithout}<button class="link quiet" disabled={busy} onclick={() => onWithout(liking.id)} aria-label={t("taste.drop", { text: liking.text })}>✕</button>{/if}
        </li>
      {/each}
    </ul>
    {#if onWithout}<p class="ui-muted hint">{t("taste.dropHint")}</p>{/if}
  {/if}

  {#if changing}
    {#snippet field()}
      <label class="change">
        {t("journey.picture.changeHint")}
        <textarea bind:value={text} rows="3" disabled={busy}></textarea>
      </label>
    {/snippet}
    {#if harness}
      <Attachments draft={attached} {harness} disabled={busy}>
        <Dictate bind:value={text} disabled={busy}>{@render field()}</Dictate>
      </Attachments>
    {:else}
      {@render field()}
    {/if}
    <div class="actions">
      <button class="ui-btn primary" onclick={() => onRevise(withAnswers(text, picture.questions, given), attached.selection())} disabled={busy || attached.pending > 0 || !text.trim()}>{t("journey.picture.send")}</button>
      <button class="ui-btn" onclick={() => (changing = false)} disabled={busy}>{t("journey.cancel")}</button>
    </div>
  {:else}
    {#if forecast}<ForecastBox {forecast} quota={effort?.quota ?? []} {busy} adjustable={!!harness} bind:limit />{/if}
    {#if onThrift && effort}<div class="thrift"><ThriftField value={thrift} sparing={effort.sparing} {busy} onChange={onThrift} /></div>{/if}
    <div class="actions">
      <button class="ui-btn primary big" onclick={() => confirm()} disabled={busy || limit === undefined}>{t(existing ? "takeover.go" : "journey.picture.go")}</button>
      {#if harness}<button class="ui-btn" onclick={() => (night = !night)} disabled={busy} aria-expanded={night}>{t("journey.tonight.go")}</button>{/if}
      <button class="ui-btn" onclick={() => (changing = true)} disabled={busy}>{t("journey.picture.change")}</button>
    </div>
    {#if night}<div class="night"><TonightForm busy={busy || limit === undefined} onPlan={confirm} /></div>{/if}
  {/if}
</section>

<style>
  .picture { padding: 28px; }
  h2 { font-size: 20px; margin: 0 0 6px; }
  h3 { font-size: 14px; margin: 24px 0 10px; }
  .summary { font-size: 15px; line-height: 1.6; margin: 0; }
  .features { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  .features li { display: flex; gap: 12px; align-items: flex-start; }
  .features li.out { opacity: 0.55; }
  .features li.out strong { text-decoration: line-through; }
  .tick { color: var(--ok-fg); font-weight: 700; }
  .grow { flex: 1; }
  small { display: block; line-height: 1.5; margin-top: 2px; }
  .link { border: 0; background: transparent; color: var(--accent); cursor: pointer; font: inherit; padding: 2px 6px; }
  .link.quiet { color: var(--text-muted); }
  fieldset { display: grid; gap: 8px; min-width: 0; border: 0; margin: 0 0 14px; padding: 0; }
  .choices { display: flex; flex-wrap: wrap; gap: 8px; }
  .choice { display: flex; align-items: center; gap: 8px; border: 1px solid var(--border); border-radius: 10px; padding: 9px 14px; cursor: pointer; }
  .choice:has(input:checked) { border-color: var(--accent); background: var(--accent-soft); }
  .choice small { margin: 0; }
  .taste { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: 8px; }
  .taste li { display: flex; align-items: center; gap: 4px; border: 1px solid var(--border); border-radius: 999px; padding: 4px 12px; font-size: 13px; }
  .hint { margin: 8px 0 0; font-size: 12px; }
  .skipped { margin: 0; }
  dl { grid-template-columns: 170px 1fr; font-size: 13px; line-height: 1.5; }
  @media (max-width: 520px) { dl { grid-template-columns: 1fr; } }
  .actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 24px; }
  .night { margin-top: 18px; }
  .thrift { margin-top: 16px; }
  .thrift:empty { display: none; }
  .big { font-size: 15px; padding: 10px 22px; font-weight: 500; }
  .change { display: flex; flex-direction: column; gap: 8px; margin-top: 24px; font-weight: 500; }
</style>
