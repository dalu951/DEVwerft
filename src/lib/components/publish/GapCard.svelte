<script lang="ts">
  // Hat die Fassung, die online steht, bekannte Sicherheitslücken? (ADR-0162)
  // Verglichen wird im Hintergrund, hier stehen Ergebnis und Korrektur.
  import { untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import { calmText, canMend, gapsOf, handOver, link, names, nextSteps, shieldApi, type ShieldState } from "#lib/shield";
  import { checkedText } from "#lib/uptime";

  let {
    path,
    onPublish,
    onExport,
    busy,
  }: {
    path: string;
    /** Bereitet die geprüfte Fassung vor. Online geht sie erst nach einem weiteren Klick. */
    onPublish: () => void;
    /** Bereitet sie als Ordner vor, für einen Server, den DEVwerft nicht kennt. */
    onExport: () => void;
    busy: boolean;
  } = $props();

  let view = $state<ShieldState | null>(null);
  let checking = $state(false);
  let asking = $state(false);
  let error = $state<string | null>(null);
  let card = $state<HTMLElement | null>(null);
  const wanted = untrack(() => inbox.take(path, ["shield"]));

  const gaps = $derived(view ? gapsOf(view) : []);

  // Vom Posteingang aus gleich zur richtigen Stelle.
  $effect(() => {
    if (wanted && card) card.scrollIntoView({ block: "center" });
  });

  async function run(work: () => Promise<ShieldState | null>) {
    error = null;
    try {
      view = await work();
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    const project = path;
    untrack(() => run(() => shieldApi.get(project)));
    const again = (e: { payload: string }) => {
      if (e.payload === project) run(() => shieldApi.get(project));
    };
    const stops = ["shield-changed", "publish-changed", "uptime-changed", "journey-changed"].map((name) => listen<string>(name, again));
    return () => stops.forEach((stop) => void stop.then((off) => off()).catch(() => {}));
  });

  async function check() {
    checking = true;
    await run(() => shieldApi.check(path));
    checking = false;
  }

  async function mend() {
    asking = true;
    await run(() => shieldApi.mend(path));
    asking = false;
  }

  /** Lehnt der Kern ab, soll das Häkchen wieder zeigen, was gilt. */
  async function alone(box: HTMLInputElement) {
    await run(() => shieldApi.alone(path, box.checked));
    box.checked = !!view?.alone;
  }
</script>

{#if view}
  <section bind:this={card} aria-labelledby="shield-title">
    <div class="row">
      <h3 id="shield-title">{t("shield.title")}</h3>
      {#if view.state === "fine"}
        <span class="ui-badge {view.unchecked ? 'ui-warn' : 'ui-ok'}">{t(view.unchecked ? "shield.badge.partly" : "shield.badge.fine")}</span>
      {:else if view.state === "ready"}<span class="ui-badge ui-warn">{t("shield.badge.ready")}</span>
      {:else if view.state === "open"}<span class="ui-badge ui-err">{t("shield.badge.open")}</span>{/if}
      <button class="ui-btn check" onclick={check} disabled={checking || busy}>{t(checking ? "shield.checking" : "shield.now")}</button>
    </div>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

    {#if gaps.length}
      <div class="notice {view.state === 'ready' ? 'warn' : 'error'}" role="status">
        <p><strong>{t(gaps.some((gap) => gap.harmful) ? "shield.found.harmful" : "shield.found", { names: names(gaps) })}</strong></p>
        {#each nextSteps(view) as step (step)}<p><Pointed text={step} /></p>{/each}
        {#if view.state === "ready"}
          <button class="ui-btn primary" onclick={handOver(view) ? onExport : onPublish} disabled={busy}>{t(handOver(view) ? "shield.export" : "shield.publish")}</button>
        {:else if canMend(view)}
          <button class="ui-btn" onclick={mend} disabled={asking}>{t("shield.mend")}</button>
        {/if}
        <details>
          <summary>{t("shield.details")}</summary>
          <ul>
            {#each gaps as gap (gap.block)}
              <li>
                {t("shield.version", { block: gap.block, version: gap.versions.join(", ") })}
                {#each gap.ids as id (id)}
                  <a href={link(id)} target="_blank" rel="noreferrer">{id}</a>
                {/each}
              </li>
            {/each}
          </ul>
        </details>
      </div>
    {/if}
    <p class="ui-muted">
      {#if !gaps.length}{calmText(view)}{/if}
      {#if view.checked_at}{checkedText(view.checked_at)}{/if}
    </p>

    {#if !view.server}
      <div>
        <label class="choice"><input type="checkbox" checked={view.alone} onchange={(e) => alone(e.currentTarget)} /> {t("shield.alone")}</label>
        <p class="ui-muted small">{t("shield.aloneHint")}</p>
      </div>
    {/if}
  </section>
{:else if error}
  <div class="notice error" role="alert"><Pointed text={error} /></div>
{/if}

<style>
  section { display: flex; flex-direction: column; gap: 10px; padding-top: 14px; border-top: 1px solid var(--border); }
  h3 { font-size: 14px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  .row { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .check { margin-left: auto; }
  .notice { margin: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; line-height: 1.5; white-space: normal; overflow-wrap: anywhere; }
  .notice ul { margin: 6px 0 0; padding-left: 18px; }
  .notice a { color: inherit; }
  summary { cursor: pointer; font-weight: 500; }
  .choice { display: flex; gap: 8px; align-items: center; }
  .small { font-size: 12px; margin: 4px 0 0 24px; }
</style>
