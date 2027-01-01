<script lang="ts">
  // Verratene Schlüssel geführt austauschen (ADR-0142).
  import Pointed from "#lib/components/Pointed.svelte";
  import { openInEditor } from "#lib/files.svelte";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { leakOrigin, leakStep, leakTitle, leakWish, leaksApi, openLeaks, type Leak, type LeakPlace, type Leaks, type Verdict } from "#lib/leaks";

  let {
    leaks = $bindable(),
    path,
    product = null,
  }: {
    leaks: Leaks;
    path: string;
    /** In „Mein Produkt“: ob die Karte „Zugangsschlüssel“ da ist und wie ein Wunsch an den Agenten geht. */
    product?: { keys: boolean; busy: boolean; onWish: (text: string) => void } | null;
  } = $props();

  let busy = $state(false);
  let error = $state<string | null>(null);
  let done = $state(false);
  let heading: HTMLElement;

  const open = $derived(openLeaks(leaks));
  const settled = $derived(leaks.list.filter((leak) => leak.settled));

  async function settle(leak: Leak, verdict: Verdict | null) {
    busy = true;
    error = null;
    try {
      leaks = await leaksApi.settle(path, leak.id, verdict);
      done = verdict !== null;
      // Der gedrückte Knopf ist weg, die Tastatur soll trotzdem hier weitermachen.
      heading.focus();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  const date = (at: number) => new Date(at * 1000).toLocaleDateString(i18n.locale);
  const host = (url: string) => new URL(url).host;
  const place = (at: LeakPlace) => ({ file: at.file, line: at.line });
  const enter = (leak: Leak) => {
    if (!product) return t("leaks.enter.repo");
    if (product.keys) return t("leaks.enter.keys");
    return t(leak.current.length ? "leaks.enter.wish" : "leaks.enter.product");
  };
</script>

{#snippet link(step: string, url: string | undefined)}
  {#if url}<a href={url} target="_blank" rel="noreferrer" aria-label={t("leaks.goToFor", { step, host: host(url) })}>{t("leaks.goTo", { host: host(url) })}</a>{/if}
{/snippet}

<section class="ui-card leaks" class:asks={open.length > 0} aria-labelledby="leaks-title">
  <h2 id="leaks-title" tabindex="-1" bind:this={heading}>{t("leaks.title")}</h2>
  {#if open.length}
    <p>{t("leaks.intro")}</p>
    <p class="ui-muted">{t("leaks.urgent")}</p>
  {/if}
  {#if leaks.shallow}<p class="notice warn">{t("leaks.shallow")}</p>{/if}
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if done}<div class="notice ok" role="status">{t("leaks.settled")}</div>{/if}

  <ul class="open">
    {#each open as leak, i (leak.id)}
      {@const title = leakTitle(leak)}
      <li>
        <details open={i === 0}>
          <summary><strong>{title}</strong></summary>
          <div class="inner">
            <p>{leak.origin ? leakOrigin(leak.origin) : t("leaks.uncommitted")}</p>
            {#if leak.current.length}
              <p>{t("leaks.current")}</p>
              <ul class="places">
                {#each leak.current as at (`${at.file}:${at.line}`)}
                  <li>
                    <code>{t("leaks.place", place(at))}</code>
                    <button class="ui-btn" onclick={() => openInEditor(path, at.file, at.line)} aria-label={t("leaks.openPlace", place(at))}>{t("common.open")}</button>
                  </li>
                {/each}
              </ul>
            {:else}
              <p class="ui-muted">{t("leaks.gone")}</p>
            {/if}

            <h3>{t("leaks.steps")}</h3>
            <ol>
              <li>
                <strong>{t("leaks.step.create")}</strong>
                <p>{leakStep(leak, "create")}</p>
                {@render link(t("leaks.step.create"), leak.provider?.create)}
              </li>
              <li>
                <strong>{t("leaks.step.enter")}</strong>
                <p>{enter(leak)}</p>
                {#if product && leak.current.length}
                  <button class="ui-btn" onclick={() => product.onWish(leakWish(leak))} disabled={busy || product.busy} aria-label={t("leaks.actionFor", { action: t("leaks.wishButton"), title })}>{t("leaks.wishButton")}</button>
                {/if}
              </li>
              <li>
                <strong>{t("leaks.step.revoke")}</strong>
                <p>{leakStep(leak, "revoke")}</p>
                {@render link(t("leaks.step.revoke"), leak.provider?.revoke)}
              </li>
            </ol>
            <div class="row">
              <button class="ui-btn primary" onclick={() => settle(leak, "revoked")} disabled={busy} aria-label={t("leaks.actionFor", { action: t("leaks.revoked"), title })}>{t("leaks.revoked")}</button>
              <button class="ui-btn" onclick={() => settle(leak, "harmless")} disabled={busy} aria-label={t("leaks.actionFor", { action: t("leaks.harmless"), title })}>{t("leaks.harmless")}</button>
            </div>
          </div>
        </details>
      </li>
    {/each}
  </ul>
  {#if open.length}<p class="ui-muted small">{t("leaks.markHint", { marker: "devwerft:ignore" })}</p>{/if}

  {#if settled.length}
    <details class="settled">
      <summary>{t("leaks.done", { count: settled.length })}</summary>
      <ul class="places">
        {#each settled as leak (leak.id)}
          {@const title = leakTitle(leak)}
          <li>
            <span>
              {title} · {leak.settled?.verdict === "revoked" ? t("leaks.doneRevoked", { date: date(leak.settled.at) }) : t("leaks.doneHarmless")}
              {#if leak.settled?.verdict === "revoked" && leak.current.length}<span class="ui-badge ui-warn">{t("leaks.stillThere")}</span>{/if}
            </span>
            <button class="ui-btn" onclick={() => settle(leak, null)} disabled={busy} aria-label={t("leaks.actionFor", { action: t("leaks.reopen"), title })}>{t("leaks.reopen")}</button>
          </li>
        {/each}
      </ul>
    </details>
  {/if}
</section>

<style>
  .leaks { display: flex; flex-direction: column; gap: 12px; }
  .asks { border-color: var(--warn-fg); }
  h2 { font-size: 15px; margin: 0; }
  h3 { font-size: 13px; margin: 4px 0 0; }
  p { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  ul { list-style: none; margin: 0; padding: 0; }
  .open:empty { display: none; }
  .open > li { border-top: 1px solid var(--border); padding: 12px 0; }
  summary { cursor: pointer; }
  .inner { display: flex; flex-direction: column; gap: 10px; padding-top: 10px; }
  .places { display: flex; flex-direction: column; gap: 6px; }
  .places li { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .settled .places { padding-top: 10px; }
  code { overflow-wrap: anywhere; }
  ol { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 10px; }
  ol p { margin: 2px 0 6px; }
  a { color: var(--accent); }
  .row { display: flex; gap: 10px; flex-wrap: wrap; }
  .small { font-size: 13px; }
</style>
