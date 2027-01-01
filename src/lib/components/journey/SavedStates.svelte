<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import Dialog from "#lib/components/Dialog.svelte";
  import { ago } from "#lib/ideas";
  import { t } from "#lib/i18n/index.svelte";
  import { groupStates, journeyApi, stateName, type Mark, type Savepoint, type StateSigns } from "#lib/journey";

  // Gesicherte Stände wiederfinden, benennen und merken (ADR-0130).
  let {
    states,
    path,
    busy,
    running,
    hasCopies,
    onBack,
    onMark,
  }: {
    /** Der erste ist der jetzige. */
    states: Savepoint[];
    path: string;
    busy: boolean;
    running: boolean;
    hasCopies: boolean;
    onBack: (state: Savepoint) => void;
    onMark: (mark: Mark) => Promise<boolean>;
  } = $props();

  let signs = $state<StateSigns | null>(null);
  let naming = $state<Savepoint | null>(null);
  let name = $state("");

  const groups = $derived(groupStates(states));

  function look() {
    // Ohne Bilder und Kennzeichen bleibt die Liste benutzbar.
    journeyApi.states(path).then(
      (found) => (signs = found),
      () => {},
    );
  }

  $effect(() => {
    void states;
    look();
  });

  $effect(() => {
    const stop = listen<string>("publish-changed", (e) => {
      if (e.payload === path) look();
    });
    return () => void stop.then((off) => off()).catch(() => {});
  });

  function rename(state: Savepoint) {
    name = state.name ?? "";
    naming = state;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    const state = naming;
    naming = null;
    if (state) await onMark({ commit: state.commit, name, starred: !!name.trim() || !!state.starred });
  }
</script>

{#snippet row(state: Savepoint)}
  {const title = $derived(stateName(state))}
  {const current = $derived(state.commit === states[0].commit)}
  <li>
    <!-- Ohne ein einziges Bild gibt es auch keine leeren Rahmen. -->
    {#if signs?.pictures.length}
      <div class="thumb">
        {#if signs.pictures.includes(state.commit)}
          {#await journeyApi.statePicture(path, state.commit) then src}
            <img {src} alt={t("journey.saved.picture", { name: title })} />
          {:catch}<span></span>{/await}
        {/if}
      </div>
    {/if}
    <div class="what">
      <span class="name">{title}</span>
      <span class="ui-muted small">{state.name ? `${state.label} · ${ago(state.at)}` : ago(state.at)}</span>
      <span class="signs">
        {#if current}<span class="ui-badge ui-ok">{t("journey.saved.current")}</span>{/if}
        {#if signs?.online === state.commit}
          <span class="ui-badge ui-ok">{t("journey.saved.online")}</span>
        {:else if signs?.published[state.commit]}
          <span class="ui-badge ui-neutral">{t("journey.saved.published", { when: ago(signs.published[state.commit]) })}</span>
        {/if}
      </span>
    </div>
    <button
      class={["ui-btn star", state.starred && "on"]}
      aria-pressed={!!state.starred}
      aria-label={t("journey.saved.star", { name: title })}
      title={t("journey.saved.star", { name: title })}
      onclick={() => onMark({ commit: state.commit, name: state.name ?? "", starred: !state.starred })}
      disabled={busy}><span aria-hidden="true">{state.starred ? "★" : "☆"}</span></button
    >
    <button class="ui-btn" aria-label={t("journey.saved.renameOf", { name: title })} onclick={() => rename(state)} disabled={busy}>{t("journey.saved.rename")}</button>
    {#if !current}
      <button class="ui-btn" onclick={() => onBack(state)} disabled={busy || running}>{t("journey.saved.back")}</button>
    {:else if hasCopies}
      <button class="ui-btn" onclick={() => onBack(state)} disabled={busy || running}>{t("journey.travel.open")}</button>
    {/if}
  </li>
{/snippet}

<section aria-labelledby="saved-title">
  <h2 id="saved-title">{t("journey.saved.title")}</h2>
  <p class="ui-muted small">{t("journey.saved.hint")}{#if running} {t("journey.saved.busy")}{/if}</p>
  <p class="ui-muted small">{t("journey.saved.starHint")}</p>
  {#if groups.starred.length}
    <h3>{t("journey.saved.starred")}</h3>
    <ul>{#each groups.starred as state (state.commit)}{@render row(state)}{/each}</ul>
    {#if groups.others.length}<h3>{t("journey.saved.others")}</h3>{/if}
  {/if}
  <ul>{#each groups.others as state (state.commit)}{@render row(state)}{/each}</ul>
</section>

<Dialog open={naming !== null} label={t("journey.saved.renameTitle")} onClose={() => (naming = null)}>
  <form onsubmit={save}>
    <h2><label for="state-name">{t("journey.saved.renameTitle")}</label></h2>
    <input id="state-name" type="text" maxlength="60" bind:value={name} placeholder={t("journey.saved.placeholder")} />
    <p class="ui-muted small">{t("journey.saved.renameHint", { label: naming?.label ?? "" })}</p>
    <div class="actions">
      <button class="ui-btn primary">{t("journey.saved.save")}</button>
      <button type="button" class="ui-btn" onclick={() => (naming = null)}>{t("journey.cancel")}</button>
    </div>
  </form>
</Dialog>

<style>
  h2 { font-size: 15px; margin: 0; }
  section h2 { margin-top: 18px; }
  h3 { font-size: 13px; margin: 14px 0 2px; }
  p { margin: 6px 0; line-height: 1.5; }
  .small { font-size: 12px; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; gap: 10px; align-items: center; padding: 7px 0; flex-wrap: wrap; }
  .thumb { width: 80px; aspect-ratio: 16 / 10; border: 1px solid var(--border); border-radius: 6px; overflow: hidden; background: var(--neutral-bg); flex-shrink: 0; }
  .thumb img { width: 100%; height: 100%; object-fit: cover; object-position: top; display: block; }
  .what { flex: 1; min-width: 180px; display: flex; flex-direction: column; gap: 2px; }
  .name { overflow-wrap: anywhere; }
  .signs { display: flex; gap: 6px; flex-wrap: wrap; }
  .star { font-size: 16px; line-height: 1; }
  .star.on { color: var(--accent); }
  input { width: 100%; box-sizing: border-box; margin-top: 12px; }
  .actions { display: flex; gap: 8px; margin-top: 14px; }
</style>
