<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import OptionRow from "#lib/components/design/OptionRow.svelte";
  import { FONTS, RADII, SWATCHES, nearestRadius } from "#lib/design";
  import { labels, t } from "#lib/i18n/index.svelte";
  import type { JourneyState } from "#lib/journey";
  import { MAX_PINS, spotName, type PreviewSession } from "#lib/preview.svelte";

  let {
    session,
    using,
    working,
    onView,
    onSend,
  }: {
    session: PreviewSession;
    using: boolean;
    /** Im Projekt wird gerade gearbeitet, dann ist Übernehmen gesperrt. */
    working: boolean;
    onView: (view: JourneyState) => void;
    onSend: () => void;
  } = $props();

  const fontName = labels<(typeof FONTS)[number]>("design.font");
  const spot = $derived(session.spot);
  const parent = $derived(session.selected?.parent ?? null);
  const colors = $derived(spot?.paints.filter((p) => ["text", "background", "border"].includes(p.part)) ?? []);
  const corners = $derived(spot?.paints.some((p) => p.part === "corners"));
  const font = $derived(spot?.paints.find((p) => p.part === "font"));
  const heading = $derived(font?.token === "font-heading");
  const direct = $derived(!!spot?.direct || !!spot?.paints.length);
  const count = $derived(session.pins.length + (session.canPin ? 1 : 0));
</script>

<aside class="panel">
  {#if session.error}<div class="notice error" role="alert"><Pointed text={session.error} /></div>{/if}
  {#if session.note}<div class="notice ok" role="status">{session.note}</div>{/if}
  {#if working}<div class="notice warn" role="status">{t("preview.working")}</div>{/if}

  {#if session.knobs.length}
    <section class="unsaved" aria-label={t("preview.design.unsaved")}>
      <strong>{t("preview.design.unsaved")}</strong>
      {#if session.problems.length}<p class="bad">{t("preview.contrast")}</p>{/if}
      <div class="row">
        <button class="ui-btn primary" disabled={working || session.busy} onclick={() => session.saveDesign(onView)}>{t("preview.design.save")}</button>
        <button class="ui-btn" onclick={() => session.discard()}>{t("preview.design.discard")}</button>
      </div>
    </section>
  {/if}

  {#if !spot || using}
    <p class="hint">{t(using ? "preview.useHint" : "preview.pickHint")}</p>
    <p class="ui-muted small">{t("preview.safe")}</p>
  {:else}
    <section>
      <h2>{spotName(spot)}</h2>
      {#if !session.selected}
        <p class="ui-muted small">{t("preview.hidden")}</p>
      {:else if parent !== null}
        <button class="link" onclick={() => session.select(parent)}>{t("preview.wider")}</button>
      {/if}
    </section>

    {#if direct}
      <section>
        <h3>{t("preview.direct")}</h3>
        {#if spot.direct === "ready"}
          <form
            class="stack"
            onsubmit={(e) => {
              e.preventDefault();
              void session.saveText(onView);
            }}
          >
            <label class="label" for="preview-text">{t("preview.text")}</label>
            <textarea id="preview-text" class="ui-input" rows={session.text.length > 40 ? 3 : 1} maxlength="500" bind:value={session.text}></textarea>
            <button class="ui-btn" disabled={!session.canSaveText || working || session.busy}>{t("preview.text.save")}</button>
          </form>
        {:else if spot.direct}
          <p class="ui-muted small">{t(`preview.text.${spot.direct}`)}</p>
        {/if}

        {#each colors as paint (paint.part)}
          {const value = $derived(session.color(paint))}
          {const name = $derived(t(`preview.color.${paint.part as "text" | "background" | "border"}`))}
          <div class="color" role="group" aria-label={name}>
            <span class="label">{name}</span>
            <div class="swatches">
              <input
                type="color"
                {value}
                aria-label={t("design.colorPick")}
                oninput={(e) => session.turn({ knob: "color", token: paint.token, value: e.currentTarget.value, dark: spot.dark })}
              />
              {#each SWATCHES as color (color)}
                <button
                  type="button"
                  class={["swatch", value === color && "on"]}
                  style:background={color}
                  aria-label={color}
                  aria-pressed={value === color}
                  onclick={() => session.turn({ knob: "color", token: paint.token, value: color, dark: spot.dark })}
                ></button>
              {/each}
            </div>
          </div>
        {/each}
        {#if corners}
          <OptionRow
            label={t("design.corners")}
            options={RADII}
            value={nearestRadius(session.corners)}
            text={(o) => t(`design.radius.${o}`)}
            onChange={(value) => session.turn({ knob: "corners", value })}
          />
        {/if}
        {#if font}
          <OptionRow
            label={t(heading ? "design.headingFont" : "design.font")}
            options={FONTS}
            value={session.font(heading)}
            text={(o) => fontName[o]}
            onChange={(value) => session.turn({ knob: "font", heading, value })}
          />
        {/if}
        {#if spot.paints.length}<p class="ui-muted small">{t("preview.everywhere")}</p>{/if}
      </section>
    {/if}

    <section class="stack">
      <h3><label for="preview-wish">{t("preview.wish")}</label></h3>
      <Dictate bind:value={session.wish}>
        <textarea id="preview-wish" class="ui-input" rows="3" maxlength="2000" bind:value={session.wish} placeholder={t("preview.wish.placeholder")}></textarea>
      </Dictate>
      {#if session.pins.length >= MAX_PINS}<p class="ui-muted small">{t("preview.pins.full", { max: MAX_PINS })}</p>{/if}
      <button class="ui-btn" disabled={!session.canPin || session.busy} onclick={() => session.pin()}>{t("preview.pin")}</button>
    </section>
  {/if}

  {#if session.pins.length}
    <section>
      <h3>{t("preview.pins")}</h3>
      <ul>
        {#each session.pins as pin (pin.number)}
          <li>
            <span class="number" aria-hidden="true">{pin.number}</span>
            <span class="grow"><strong>{pin.name}</strong>{pin.wish}</span>
            <button class="remove" aria-label={t("preview.unpin", { number: pin.number })} title={t("preview.unpin", { number: pin.number })} onclick={() => session.unpin(pin.number)}>×</button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
  {#if count}
    <div class="send">
      <button class="ui-btn primary" disabled={session.busy} onclick={onSend}>{t("preview.send", { count })}</button>
      <p class="ui-muted small">{t("preview.sendHint")}</p>
    </div>
  {/if}
</aside>

<style>
  .panel { overflow-y: auto; padding: 18px; display: flex; flex-direction: column; gap: 20px; border-left: 1px solid var(--border); background: var(--surface); }
  section, .stack { display: flex; flex-direction: column; gap: 10px; }
  .stack { align-items: flex-start; }
  h2, h3, p { margin: 0; }
  h2 { font-size: 16px; overflow-wrap: anywhere; }
  h3 { font-size: 14px; }
  p { line-height: 1.5; }
  .hint { font-size: 14px; }
  .small { font-size: 12.5px; }
  .label { font-size: 13px; font-weight: 500; }
  .notice { margin: 0; }
  textarea { width: 100%; resize: vertical; }
  .unsaved { padding: 12px; border-radius: 10px; background: var(--accent-soft); font-size: 13px; }
  .bad { color: var(--err-fg); }
  .row { display: flex; gap: 8px; flex-wrap: wrap; }
  .link { all: unset; align-self: flex-start; cursor: pointer; font-size: 13px; color: var(--accent); }
  .link:focus-visible, .remove:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .color { display: flex; flex-direction: column; gap: 6px; }
  .swatches { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .swatch { width: 22px; height: 22px; padding: 0; border: 0; border-radius: 999px; cursor: pointer; }
  .swatch.on { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--primary-bg); }
  .swatch:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
  input[type="color"] { width: 34px; height: 28px; padding: 2px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); cursor: pointer; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 10px; }
  li { display: flex; gap: 10px; align-items: flex-start; font-size: 13px; line-height: 1.5; }
  .number { flex-shrink: 0; min-width: 20px; padding: 0 6px; box-sizing: border-box; border-radius: 4px; background: #e11d48; color: #fff; font-weight: 700; text-align: center; }
  .grow { flex: 1; min-width: 0; overflow-wrap: anywhere; white-space: pre-line; }
  .grow strong { display: block; font-weight: 500; }
  .remove { all: unset; padding: 0 6px; font-size: 16px; color: var(--text-muted); cursor: pointer; }
  .remove:hover { color: var(--text); }
  .send { display: flex; flex-direction: column; gap: 8px; position: sticky; bottom: -18px; margin: auto -18px -18px; padding: 14px 18px; border-top: 1px solid var(--border); background: var(--surface); }
</style>
