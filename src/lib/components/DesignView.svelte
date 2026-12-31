<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import AppPreview from "#lib/components/design/AppPreview.svelte";
  import DesignSample from "#lib/components/design/DesignSample.svelte";
  import OptionRow from "#lib/components/design/OptionRow.svelte";
  import TasteEditor from "#lib/components/journey/TasteEditor.svelte";
  import TasteOffer from "#lib/components/journey/TasteOffer.svelte";
  import StylePicker from "#lib/components/design/StylePicker.svelte";
  import {
    DENSITIES,
    FONTS,
    MODES,
    MOTIONS,
    RADII,
    SHADOWS,
    SWATCHES,
    TEXT_SIZES,
    TINTS,
    WIDTHS,
    designApi,
    nearestRadius,
    overrideCount,
    parseHex,
    sameChoice,
    shownDark,
    type DesignChoice,
    type DesignOverview,
    type DesignPreview,
  } from "#lib/design";
  import { formatDate, labels, t } from "#lib/i18n/index.svelte";
  import { pendingTask } from "#lib/pendingTask.svelte";
  import { tasteApi, type Liking } from "#lib/taste";
  import { theme } from "#lib/theme.svelte";

  // Aussehen der Software, die in diesem Projekt entsteht (ADR-0041).
  let { repo, onNavigate }: { repo: string; onNavigate: (section: "Sitzungen") => void } = $props();

  let overview = $state<DesignOverview | null>(null);
  let draft = $state<DesignChoice | null>(null);
  let preview = $state<DesignPreview | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let saved = $state(false);
  let reloadKey = $state(0);
  let tab = $state<"sample" | "app">("sample");
  let wanted = $state<"light" | "dark">(theme.resolved());
  let hex = $state("");
  let wish = $state("");
  let likings = $state<Liking[]>([]);
  let editing = $state(false);
  let requested = 0;

  const changed = $derived(!!draft && !sameChoice(draft, overview?.choice ?? null));
  const dark = $derived(!!draft && shownDark(draft.mode, wanted));
  const own = $derived(draft ? overrideCount(draft) : 0);
  const hexInvalid = $derived(hex.trim() !== "" && parseHex(hex) === null);
  const needsMigration = $derived(
    !!overview?.choice && overview.usage.ui_files > 0 && (!overview.usage.linked || overview.usage.hardcoded > 0),
  );
  const badNames = $derived([...new Set(preview?.problems.map((p) => `--${p.text}`) ?? [])]);

  const fontName = labels<(typeof FONTS)[number]>("design.font");
  const styleName = labels("design.style");

  async function load() {
    try {
      const next = await designApi.overview(repo);
      const untouched = !draft || sameChoice(draft, overview?.choice ?? null);
      overview = next;
      if (untouched && next.choice) draft = next.choice;
    } catch (err) {
      error = String(err);
    }
  }
  load();
  $effect(() => {
    const current = repo;
    tasteApi
      .get(current)
      .then((taste) => {
        if (current === repo) likings = taste.likings;
      })
      .catch((err) => {
        if (current === repo) error = String(err);
      });
  });

  $effect(() => {
    if (!draft) return;
    const mine = ++requested;
    const choice = $state.snapshot(draft) as DesignChoice;
    hex = choice.primary;
    designApi
      .preview(choice)
      .then((result) => {
        if (mine === requested) preview = result;
      })
      .catch((err) => {
        if (mine === requested) error = String(err);
      });
  });

  function set<K extends keyof DesignChoice>(key: K, value: DesignChoice[K]) {
    if (!draft) return;
    draft = { ...draft, [key]: value };
    saved = false;
  }

  function setHex(text: string) {
    hex = text;
    const color = parseHex(text);
    if (color && color !== draft?.primary) set("primary", color);
  }

  async function save() {
    if (!draft) return;
    saving = true;
    error = null;
    try {
      await designApi.save(repo, $state.snapshot(draft) as DesignChoice);
      await load();
      saved = true;
      reloadKey += 1;
    } catch (err) {
      error = String(err);
    } finally {
      saving = false;
    }
  }

  function discard() {
    draft = overview?.choice ?? null;
  }

  async function handOver(brief: Promise<string>) {
    try {
      pendingTask.set(repo, await brief);
      onNavigate("Sitzungen");
    } catch (err) {
      error = String(err);
    }
  }
</script>

<header class="head">
  <h1>{t("design.title")}</h1>
  <div class="actions">
    {#if changed}
      <span class="ui-badge ui-warn">{t("design.unsaved")}</span>
      {#if overview?.choice}<button class="ui-btn" onclick={discard} disabled={saving}>{t("design.discard")}</button>{/if}
    {/if}
    <button class="ui-btn primary" onclick={save} disabled={!changed || saving}>{saving ? t("design.saving") : t("design.save")}</button>
  </div>
</header>
<p class="ui-muted intro">{t("design.intro")}</p>

{#if error}<p class="note ui-err" role="alert"><Pointed text={error} /></p>{/if}
{#if saved && !changed}<p class="note ui-ok" role="status">{t("design.saved")}</p>{/if}

{#if !overview}
  {#if !error}<p class="ui-muted">{t("design.loading")}</p>{/if}
{:else}
  {#if needsMigration}
    <section class="ui-card migrate">
      <div>
        <strong>{t("design.migrateTitle")}</strong>
        <p class="ui-muted">
          {overview.usage.linked
            ? t("design.migrateHardcoded", { count: overview.usage.hardcoded })
            : t("design.migrateNotLinked")}
        </p>
      </div>
      <button class="ui-btn" disabled={changed} onclick={() => handOver(designApi.migrateBrief(repo))}>{t("design.migrate")}</button>
    </section>
  {/if}

  <StylePicker bind:value={draft} />
  <div class="offer"><TasteOffer project={repo} fresh={reloadKey} onKept={(next) => (likings = next)} /></div>

  {#if draft}
    <div class="layout">
      <section class="ui-card controls">
        <div class="field">
          <span class="label">{t("design.color")}</span>
          <div class="swatches">
            {#each SWATCHES as color (color)}
              <button
                type="button"
                class={["swatch", { on: draft.primary === color }]}
                style="background: {color}"
                aria-label={color}
                aria-pressed={draft.primary === color}
                onclick={() => set("primary", color)}
              ></button>
            {/each}
          </div>
          <div class="pick">
            <input type="color" value={draft.primary} aria-label={t("design.colorPick")} oninput={(e) => setHex(e.currentTarget.value)} />
            <input
              class="ui-input code"
              value={hex}
              aria-label={t("design.colorCode")}
              aria-invalid={hexInvalid}
              spellcheck="false"
              oninput={(e) => setHex(e.currentTarget.value)}
            />
          </div>
          <span class={["small", { bad: hexInvalid, "ui-muted": !hexInvalid }]}>{hexInvalid ? t("design.colorInvalid") : t("design.colorHint")}</span>
        </div>

        <OptionRow label={t("design.mode")} options={MODES} value={draft.mode} text={(o) => t(`design.mode.${o}`)} onChange={(o) => set("mode", o)} />
        <OptionRow
          label={t("design.corners")}
          options={RADII}
          value={nearestRadius(draft.radius)}
          text={(o) => t(`design.radius.${o}`)}
          onChange={(o) => set("radius", o)}
        />
        <OptionRow label={t("design.headingFont")} options={FONTS} value={draft.headingFont} text={(o) => fontName[o]} onChange={(o) => set("headingFont", o)} />
        <OptionRow label={t("design.font")} options={FONTS} value={draft.font} text={(o) => fontName[o]} onChange={(o) => set("font", o)} />

        <details>
          <summary>{t("design.more")}</summary>
          <div class="more">
            <OptionRow label={t("design.density")} options={DENSITIES} value={draft.density} text={(o) => t(`design.density.${o}`)} onChange={(o) => set("density", o)} />
            <OptionRow label={t("design.textSize")} options={TEXT_SIZES} value={draft.textSize} text={(o) => t(`design.textSize.${o}`)} onChange={(o) => set("textSize", o)} />
            <OptionRow label={t("design.tint")} options={TINTS} value={draft.tint} text={(o) => t(`design.tint.${o}`)} onChange={(o) => set("tint", o)} />
            <OptionRow label={t("design.shadow")} options={SHADOWS} value={draft.shadow} text={(o) => t(`design.shadow.${o}`)} onChange={(o) => set("shadow", o)} />
            <OptionRow label={t("design.width")} options={WIDTHS} value={draft.width} text={(o) => t(`design.width.${o}`)} onChange={(o) => set("width", o)} />
            <OptionRow label={t("design.motion")} options={MOTIONS} value={draft.motion} text={(o) => t(`design.motion.${o}`)} onChange={(o) => set("motion", o)} />
            <label class="check">
              <input type="checkbox" checked={draft.highContrast} onchange={(e) => set("highContrast", e.currentTarget.checked)} />
              {t("design.highContrast")}
            </label>
          </div>
        </details>

        {#if own}
          <div class="own small">
            <span class="ui-muted">{t("design.overrides", { count: own })}</span>
            <button class="link" onclick={() => set("overrides", undefined)}>{t("design.overridesReset")}</button>
          </div>
        {/if}
      </section>

      <section class="ui-card preview" aria-label={t("design.preview")}>
        <div class="preview-bar">
          <div class="seg" role="tablist" aria-label={t("design.preview")}>
            <button role="tab" aria-selected={tab === "sample"} class={{ on: tab === "sample" }} onclick={() => (tab = "sample")}>{t("design.previewSample")}</button>
            <button role="tab" aria-selected={tab === "app"} class={{ on: tab === "app" }} onclick={() => (tab = "app")}>{t("design.previewApp")}</button>
          </div>
          {#if tab === "sample" && draft.mode === "auto"}
            <div class="seg" role="group" aria-label={t("design.previewMode")}>
              <button aria-pressed={!dark} class={{ on: !dark }} onclick={() => (wanted = "light")}>{t("design.mode.light")}</button>
              <button aria-pressed={dark} class={{ on: dark }} onclick={() => (wanted = "dark")}>{t("design.mode.dark")}</button>
            </div>
          {/if}
        </div>
        {#if badNames.length}<p class="note flat ui-warn">{t("design.contrast", { count: badNames.length, names: badNames.join(", ") })}</p>{/if}
        {#if tab === "app"}
          <AppPreview {repo} {reloadKey} />
        {:else if preview}
          <DesignSample values={dark ? preview.dark : preview.light} {dark} />
        {/if}
      </section>
    </div>

    <section class="ui-card wish">
      <strong>{t("design.wishTitle")}</strong>
      <p class="ui-muted">{t("design.wishText")}</p>
      <Dictate bind:value={wish}>
        <textarea class="ui-input" rows="2" bind:value={wish} placeholder={t("design.wishPlaceholder")} aria-label={t("design.wishTitle")}></textarea>
      </Dictate>
      <button class="ui-btn" disabled={!wish.trim() || changed} onclick={() => handOver(designApi.wishBrief(wish))}>{t("design.wish")}</button>
    </section>

    <section class="ui-card wish">
      <strong>{t("taste.title")}</strong>
      <p class="ui-muted">{likings.length ? t("taste.about") : t("taste.none")}</p>
      {#if likings.length}<ul class="taste">{#each likings as liking (liking.id)}<li>{liking.text}</li>{/each}</ul>{/if}
      <button class="ui-btn" onclick={() => (editing = true)}>{t(likings.length ? "taste.edit" : "taste.first")}</button>
    </section>

    {#if overview.history.length}
      <h2>{t("design.history")}</h2>
      <ul class="history">
        {#each overview.history as version (version.commit)}
          {const date = $derived(formatDate(version.time * 1000, { dateStyle: "medium" }))}
          <li class="ui-card">
            <span class="dot" style="background: {version.choice.primary}"></span>
            <span class="when"><strong>{styleName[version.choice.style] || version.choice.style}</strong><span class="ui-muted small">{date}</span></span>
            <button class="ui-btn" aria-label={t("design.restoreLabel", { date })} onclick={() => (draft = version.choice)}>{t("design.restore")}</button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
{/if}

<TasteEditor open={editing} {likings} onChange={(next) => (likings = next)} onClose={() => (editing = false)} />

<style>
  .head { position: sticky; top: 0; z-index: 5; background: var(--bg); padding: 8px 0; margin-top: -8px; }
  h1 { margin: 0; }
  .actions { display: flex; align-items: center; gap: 10px; }
  .intro { margin: 0 0 18px; }
  .note { margin: 0 0 14px; padding: 10px 14px; border-radius: 8px; }
  .note.flat { margin: 0; border-radius: 0; font-size: 13px; }
  .migrate { display: flex; align-items: center; justify-content: space-between; gap: 20px; padding: 14px 18px; margin-bottom: 18px; }
  .migrate p { margin: 4px 0 0; font-size: 13px; }
  .layout { display: grid; grid-template-columns: 320px minmax(0, 1fr); gap: 16px; align-items: start; margin-top: 16px; }
  .controls { display: flex; flex-direction: column; gap: 18px; padding: 18px; }
  .field { display: flex; flex-direction: column; gap: 8px; }
  .label { font-weight: 500; font-size: 13px; }
  .small { font-size: 12px; }
  .bad { color: var(--err-fg); }
  .swatches { display: flex; flex-wrap: wrap; gap: 6px; }
  .swatch { width: 26px; height: 26px; padding: 0; border: 0; border-radius: 999px; cursor: pointer; }
  .swatch.on { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--primary-bg); }
  .swatch:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
  .pick { display: flex; gap: 8px; align-items: center; }
  input[type="color"] { width: 40px; height: 36px; padding: 2px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface); cursor: pointer; }
  .code { width: 110px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  summary { cursor: pointer; font-size: 13px; font-weight: 500; }
  .more { display: flex; flex-direction: column; gap: 16px; margin-top: 14px; }
  .check { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .own { display: flex; justify-content: space-between; gap: 10px; }
  .link { all: unset; cursor: pointer; color: var(--accent); }
  .link:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .preview { padding: 0; overflow: hidden; position: sticky; top: 56px; }
  .preview-bar { display: flex; justify-content: space-between; gap: 10px; padding: 8px 10px; border-bottom: 1px solid var(--border); }
  .seg { display: flex; gap: 2px; padding: 2px; border-radius: 9px; background: var(--surface-hover); }
  .seg button { all: unset; padding: 4px 12px; font-size: 12.5px; border-radius: 7px; cursor: pointer; }
  .seg button.on { background: var(--surface); font-weight: 500; }
  .seg button:focus-visible { outline: 2px solid var(--accent); }
  .wish { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; margin-top: 16px; }
  .wish p { margin: 0; font-size: 13px; }
  .wish textarea { width: 100%; resize: vertical; }
  .offer { margin-top: 16px; }
  .offer:empty { display: none; }
  .taste { margin: 0; padding-left: 20px; line-height: 1.7; }
  .history { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 10px; }
  .history li { display: flex; align-items: center; gap: 12px; padding: 10px 14px; }
  .dot { width: 22px; height: 22px; border-radius: 999px; flex: none; }
  .when { flex: 1; display: flex; flex-direction: column; }
  @media (max-width: 1080px) { .layout { grid-template-columns: minmax(0, 1fr); } .preview { position: static; } }
</style>
