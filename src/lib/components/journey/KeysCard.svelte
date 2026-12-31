<script lang="ts">
  // Zugangsschlüssel für Dienste, die das Produkt benutzt (ADR-0129).
  import { t } from "#lib/i18n/index.svelte";
  import type { ProductKey } from "#lib/journey";

  let {
    keys,
    asks,
    busy,
    onSet,
    onForget,
    onLater,
    onWish,
  }: {
    keys: ProductKey[];
    /** Der Weg wartet auf die Schlüssel. */
    asks: boolean;
    busy: boolean;
    onSet: (name: string, value: string) => Promise<boolean>;
    onForget: (name: string) => Promise<boolean>;
    onLater: () => void;
    onWish: (text: string) => void;
  } = $props();

  let values = $state<Record<string, string>>({});
  /** Hier wird ein eingetragener Schlüssel gerade ersetzt. */
  let replacing = $state<string | null>(null);

  async function save(event: SubmitEvent, name: string) {
    event.preventDefault();
    if (!(await onSet(name, values[name] ?? ""))) return;
    values[name] = "";
    replacing = null;
  }

  const named = (action: string, key: ProductKey) => t("journey.keys.nameOf", { action, service: key.service, name: key.name });
</script>

{#snippet entry(key: ProductKey)}
  <form onsubmit={(event) => save(event, key.name)}>
    <label>
      {t("journey.keys.field", { service: key.service, name: key.name })}
      <input class="ui-input" type="password" autocomplete="off" spellcheck="false" bind:value={values[key.name]} disabled={busy} />
    </label>
    <button class="ui-btn" class:primary={!key.exposed} disabled={busy || !values[key.name]?.trim()}>{t("journey.keys.save")}</button>
    {#if replacing === key.name}<button type="button" class="ui-btn" onclick={() => (replacing = null)}>{t("journey.cancel")}</button>{/if}
  </form>
{/snippet}

<section class="ui-card keys" class:asks aria-labelledby="journey-keys">
  <h2 id="journey-keys">{t("journey.keys.title")}</h2>
  <p>{t("journey.keys.intro")}</p>
  <ul>
    {#each keys as key (key.name)}
      <li>
        <div class="row">
          <strong>{key.service}</strong>
          <span class="ui-badge" class:ui-ok={key.set} class:ui-neutral={!key.set}>{t(key.set ? "journey.keys.set" : "journey.keys.missing")}</span>
        </div>
        <p>{key.purpose}</p>
        {#if key.exposed}
          <p class="notice warn">{t("journey.keys.exposed")}</p>
          <div class="row">
            <button class="ui-btn primary" onclick={() => onWish(t("journey.keys.otherWish", { service: key.service, name: key.name }))} disabled={busy} aria-label={named(t("journey.keys.other"), key)}>{t("journey.keys.other")}</button>
          </div>
        {/if}
        {#if key.set}
          <div class="row">
            {#if replacing !== key.name}<button class="ui-btn" onclick={() => (replacing = key.name)} disabled={busy} aria-label={named(t("journey.keys.replace"), key)}>{t("journey.keys.replace")}</button>{/if}
            <button class="ui-btn" onclick={() => onForget(key.name)} disabled={busy} aria-label={named(t("journey.keys.remove"), key)}>{t("journey.keys.remove")}</button>
          </div>
          {#if replacing === key.name}{@render entry(key)}{/if}
        {:else}
          <p><strong>{t(`journey.keys.cost.${key.cost}`)}</strong>{#if key.price}: {key.price}{/if} <span class="ui-muted">{t("journey.keys.price")}</span></p>
          {#if key.steps}<p>{key.steps}</p>{/if}
          {#if key.url && key.host}<p><a href={key.url} target="_blank" rel="noreferrer">{t("journey.keys.get", { host: key.host })}</a></p>{/if}
          {#if key.exposed}
            <details><summary>{t("journey.keys.anyway")}</summary>{@render entry(key)}</details>
          {:else}
            {@render entry(key)}
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
  {#if asks}
    <div class="row">
      <button class="ui-btn" onclick={onLater} disabled={busy}>{t("journey.keys.later")}</button>
      <span class="ui-muted">{t("journey.keys.laterHint")}</span>
    </div>
  {/if}
</section>

<style>
  .keys { display: flex; flex-direction: column; gap: 14px; }
  .asks { border-color: var(--warn-fg); }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 14px; }
  li { display: flex; flex-direction: column; gap: 10px; padding-top: 14px; border-top: 1px solid var(--border); }
  a { color: var(--accent); }
  .row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  form { display: flex; align-items: flex-end; gap: 10px; flex-wrap: wrap; }
  label { flex: 1; min-width: 220px; display: flex; flex-direction: column; gap: 6px; font-weight: 500; }
  summary { cursor: pointer; }
  details form { margin-top: 10px; }
</style>
