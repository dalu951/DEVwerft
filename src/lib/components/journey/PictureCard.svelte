<script lang="ts">
  // Der einzige geplante Halt: Stimmt das Bild? Alles ist vorausgewählt, ein
  // Klick genügt.
  import Dictate from "#lib/components/Dictate.svelte";
  import { AttachmentDraft, type Selection } from "#lib/attachments.svelte";
  import Attachments from "#lib/components/Attachments.svelte";
  import ExplainChoice from "#lib/components/ExplainChoice.svelte";
  import type { HarnessKind } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import type { ProductPicture } from "#lib/journey";

  let {
    picture,
    busy,
    harness,
    project,
    onConfirm,
    onRevise,
  }: {
    picture: ProductPicture;
    busy: boolean;
    /** Ohne ihn, am Handy, gibt es keine Anhänge. */
    harness?: HarnessKind;
    /** Projektordner. Ohne ihn, am Handy, gibt es keine Erklärungen. */
    project?: string;
    onConfirm: (picture: ProductPicture) => void;
    onRevise: (text: string, files: Selection | null) => void;
  } = $props();

  let left = $state<string[]>([]);
  let answers = $state<Record<number, string>>({});
  let changing = $state(false);
  let text = $state("");
  const attached = new AttachmentDraft();

  const kept = $derived(picture.features.filter((f) => !left.includes(f.title)));

  function confirm() {
    const plain = $state.snapshot(picture) as ProductPicture;
    onConfirm({
      ...plain,
      features: plain.features.filter((f) => !left.includes(f.title)),
      later: [...plain.later, ...left],
      questions: plain.questions.map((q, i) => ({ ...q, answer: answers[i] ?? q.options[q.recommended] })),
    });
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
        {:else if kept.length > 1}
          <button class="link quiet" onclick={() => (left = [...left, f.title])} aria-label={t("journey.picture.remove", { name: f.title })}>✕</button>
        {/if}
      </li>
    {/each}
  </ul>

  {#if picture.questions.length}
    <h3>{t("journey.picture.questions")}</h3>
    {#each picture.questions as q, i (q.question)}
      <fieldset>
        <legend>{q.question}</legend>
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
        {#if project && harness}
          <ExplainChoice
            choice={{ question: q.question, options: q.options.map((label) => ({ label })) }}
            by={{ project, harness, topic: `${picture.title}: ${picture.summary}` }}
          />
        {/if}
      </fieldset>
    {/each}
  {/if}

  <dl>
    {#if picture.audience}<dt>{t("journey.picture.audience")}</dt><dd>{picture.audience}</dd>{/if}
    {#if picture.technology}<dt>{t("journey.picture.technology")}</dt><dd>{picture.technology}</dd>{/if}
    {#if picture.storage === "data" || picture.storage === "accounts"}
      <dt>{t("journey.picture.storage")}</dt><dd>{t(`journey.picture.storage.${picture.storage}`)}</dd>
    {/if}
    {#if picture.later.length}<dt>{t("journey.picture.later")}</dt><dd>{picture.later.join(", ")}</dd>{/if}
  </dl>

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
      <button class="ui-btn primary" onclick={() => onRevise(text, attached.selection())} disabled={busy || attached.pending > 0 || !text.trim()}>{t("journey.picture.send")}</button>
      <button class="ui-btn" onclick={() => (changing = false)} disabled={busy}>{t("journey.cancel")}</button>
    </div>
  {:else}
    <div class="actions">
      <button class="ui-btn primary big" onclick={confirm} disabled={busy}>{t("journey.picture.go")}</button>
      <button class="ui-btn" onclick={() => (changing = true)} disabled={busy}>{t("journey.picture.change")}</button>
    </div>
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
  fieldset { border: 0; margin: 0 0 14px; padding: 0; }
  legend { padding: 0; margin-bottom: 8px; }
  .choices { display: flex; flex-wrap: wrap; gap: 8px; }
  .choice { display: flex; align-items: center; gap: 8px; border: 1px solid var(--border); border-radius: 10px; padding: 9px 14px; cursor: pointer; }
  .choice:has(input:checked) { border-color: var(--accent); background: var(--accent-soft); }
  .choice small { margin: 0; }
  dl { grid-template-columns: 170px 1fr; font-size: 13px; line-height: 1.5; }
  @media (max-width: 520px) { dl { grid-template-columns: 1fr; } }
  .actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 24px; }
  .big { font-size: 15px; padding: 10px 22px; font-weight: 500; }
  .change { display: flex; flex-direction: column; gap: 8px; margin-top: 24px; font-weight: 500; }
</style>
