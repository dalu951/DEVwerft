<script lang="ts">
  import type { RemoteProduct } from "#lib/afar.svelte";
  import OnlineCard from "#lib/components/companion/OnlineCard.svelte";
  import EffortCard from "#lib/components/journey/EffortCard.svelte";
  import NeedCard from "#lib/components/journey/NeedCard.svelte";
  import PictureCard from "#lib/components/journey/PictureCard.svelte";
  import TrialCard from "#lib/components/journey/TrialCard.svelte";
  import { ago } from "#lib/ideas";
  import { t } from "#lib/i18n/index.svelte";
  import { headline, logText, nowText, progress, readyText, station, waitingText } from "#lib/journey";
  import { wishText } from "#lib/preview.svelte";
  import { MAX_MESSAGE } from "#lib/talk.svelte";

  // „Mein Produkt“ am Handy: Stand, Bilder, Fragen und Wünsche (ADR-0078).
  let {
    product,
    online,
    canDecide,
    canExplain,
  }: {
    product: RemoteProduct;
    online: boolean;
    /** Am Rechner freigegeben. */
    canDecide: boolean;
    /** Der Rechner kann Fragen einfach erklären. */
    canExplain: boolean;
  } = $props();

  let wish = $state("");
  let wished = $state(false);

  const view = $derived(product.view);
  const j = $derived(view?.journey);
  const status = $derived(j?.status);
  const working = $derived(view?.running || status?.state === "working");
  const steps = $derived(progress(view?.steps ?? []));
  const waiting = $derived([...(j?.wishes ?? []), ...(j?.inbox ?? [])].map(wishText));
  const busy = $derived(product.busy || !online);
  const subline = $derived.by(() => {
    if (j && status?.state === "idle") return readyText(j);
    if (status?.state === "paused") return t("journey.sub.paused");
    return status?.state === "waiting" ? waitingText(status) : null;
  });

  async function send(event: SubmitEvent) {
    event.preventDefault();
    const text = wish;
    wish = "";
    wished = false;
    if (await product.act({ do: "wish", text: text.trim() })) wished = true;
    else wish = wish ? `${text}\n\n${wish}` : text;
  }
</script>

{#if product.error}<div class="notice error" role="alert">{product.error}</div>{/if}

{#if !view || !j || !status}
  {#if !product.error}<p class="muted small">{t("common.loading")}</p>{/if}
{:else}
  <h1>{headline(view)}</h1>
  {#if subline}<p class="muted small">{subline}</p>{/if}

  <div class="cards">
    {#if status.state === "needs-you" && !view.running}
      <!-- Ein `inert` statt fehlender Karte: Wer nicht antworten darf, soll die Frage trotzdem lesen. -->
      <div inert={!canDecide}>
        {#if status.need === "confirm" && j.picture}
          {#key view.seen}
            <PictureCard
              picture={j.picture}
              taste={j.taste}
              {busy}
              large
              existing={!!j.taken}
              effort={view.effort}
              asker={canExplain ? product.explainer : null}
              onConfirm={(picture) => product.confirm(picture)}
              onRevise={(text) => product.act({ do: "revise", text })}
            />
          {/key}
        {:else}
          <NeedCard
            need={status}
            {busy}
            onRetry={(hint, ways) => product.act({ do: "retry", hint, ways })}
            onSkip={() => product.act({ do: "skip" })}
            onContinue={() => product.act({ do: "continue" })}
          />
        {/if}
      </div>
    {:else if working}
      <div class="ui-card now" aria-live="polite">
        <span class="spin" aria-hidden="true"></span>
        <span>
          {#if view.live.task}<strong>{view.live.task.title}</strong>{/if}
          <span class:muted={view.live.task !== null}>{nowText(view)}</span>
        </span>
      </div>
    {/if}

    {#if view.steps.length && status.state !== "idle"}
      <div class="ui-card">
        <p class="small muted">{t("journey.progress", { done: steps.done, total: steps.total })}</p>
        <div class="bar" role="progressbar" aria-valuenow={steps.percent} aria-valuemin="0" aria-valuemax="100" aria-label={t("journey.steps")}>
          <span style:width="{steps.percent}%"></span>
        </div>
      </div>
    {/if}

    {#if view.effort && station(j.stage) >= 1}<EffortCard effort={view.effort} {busy} />{/if}

    {#if canDecide && !working && status.state === "waiting"}
      <button class="ui-btn primary" onclick={() => product.act({ do: "continue" })} disabled={busy}>{t(status.reason === "tonight" ? "journey.tonight.now" : "journey.resumeNow")}</button>
    {/if}
    {#if canDecide && (working || status.state === "waiting")}
      <button class="ui-btn" onclick={() => product.act({ do: "pause" })} disabled={busy}>{t("journey.pause")}</button>
    {:else if canDecide && status.state === "paused"}
      <button class="ui-btn primary" onclick={() => product.act({ do: "continue" })} disabled={busy}>{t("journey.resume")}</button>
    {/if}

    {#if view.uptime}
      <OnlineCard uptime={view.uptime} {busy} onWish={canDecide ? (text) => product.act({ do: "wish", text }) : null} onRepair={canDecide ? () => product.act({ do: "mend" }) : null} />
    {/if}

    {#if j.trial}
      <TrialCard lacking={j.taken?.missing} report={j.trial} path="" ready={false} onShow={async () => {}} load={product.picture} />
    {/if}

    {#if canDecide && station(j.stage) >= 2}
      <form class="ui-card" onsubmit={send}>
        <h2><label for="phone-wish">{t("journey.wish.title")}</label></h2>
        <!-- Unter 16px zoomt iOS beim Tippen hinein. -->
        <textarea id="phone-wish" rows="3" maxlength={MAX_MESSAGE} bind:value={wish} placeholder={t("journey.wish.placeholder")}></textarea>
        <button class="ui-btn primary" disabled={busy || !wish.trim()}>{t("journey.wish.send")}</button>
        {#if wished}<p class="small" role="status">{t("mobile.wished")}</p>{/if}
      </form>
    {:else if !canDecide}
      <p class="muted small">{t("mobile.decideOff")}</p>
    {/if}

    {#if waiting.length}
      <ul class="ui-card plain">
        {#each waiting as text, i (i)}<li><span class="ui-badge ui-neutral">{t("journey.wish.waiting")}</span> {text}</li>{/each}
      </ul>
    {/if}

    <div class="ui-card">
      <h2>{t("journey.log.title")}</h2>
      <ul class="plain">
        {#each j.log as entry, i (`${entry.at}-${j.log.length - i}`)}
          <li>{logText(entry)} <span class="muted small">{ago(entry.at)}</span></li>
        {/each}
      </ul>
    </div>
  </div>
{/if}

<style>
  h1 { font-size: 20px; line-height: 1.3; margin: 0 0 6px; overflow-wrap: anywhere; }
  h2 { font-size: 15px; margin: 0 0 10px; }
  p { margin: 0; }
  .small { font-size: 12.5px; line-height: 1.5; }
  .cards { display: grid; grid-template-columns: minmax(0, 1fr); gap: 14px; margin-top: 16px; }
  .cards :global(.ui-btn) { min-height: 44px; }
  [inert] { opacity: 0.65; }
  .now { display: flex; gap: 12px; align-items: center; }
  .now strong, .now strong + span { display: block; }
  .spin { flex: none; width: 18px; height: 18px; box-sizing: border-box; border-radius: 50%; border: 2px solid var(--border); border-top-color: var(--text); animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
  .bar { height: 8px; margin-top: 8px; border-radius: 999px; background: var(--border-subtle); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--primary-bg); }
  .cards :global(textarea) { width: 100%; box-sizing: border-box; font: inherit; font-size: 16px; }
  form { display: grid; gap: 10px; }
  form h2 { margin: 0; }
  .plain { list-style: none; margin: 0; display: grid; gap: 10px; font-size: 14px; overflow-wrap: anywhere; }
  .plain:not(.ui-card) { padding: 0; }
</style>
