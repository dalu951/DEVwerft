<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { onDestroy, onMount, untrack } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import PreviewPanel from "#lib/components/journey/PreviewPanel.svelte";
  import PreviewStage from "#lib/components/journey/PreviewStage.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import type { JourneyState } from "#lib/journey";
  import { PreviewSession, failureText } from "#lib/preview.svelte";
  import { trialApi } from "#lib/trial";

  // Dein Produkt per Klick ändern (ADR-0071).
  let {
    path,
    working,
    onView,
    onClose,
  }: {
    path: string;
    working: boolean;
    onView: (view: JourneyState) => void;
    onClose: (sent: boolean) => void;
  } = $props();

  // Der Arbeitsbereich gehört zu einem Projekt und wird beim Wechsel neu gebaut.
  const session = new PreviewSession(untrack(() => path));
  let using = $state(false);
  let asking = $state(false);
  let fetching = $state(false);

  const failure = $derived(session.failure);
  const scene = $derived(session.scene);
  const page = (by: number) => session.act({ do: "scroll", by: by * (scene?.height ?? 0) * 0.8 });

  onMount(() => void session.open());
  onDestroy(() => session.close());

  // Hat jemand am Produkt gearbeitet, ist das Bild veraltet.
  let worked = false;
  $effect(() => {
    if (worked && !working) untrack(() => void session.act({ do: "refresh" }));
    worked = working;
  });

  function close() {
    if (asking) return;
    if (session.dirty) asking = true;
    else onClose(false);
  }

  async function send() {
    if (await session.send(onView)) onClose(true);
  }

  async function fetchBrowser() {
    fetching = true;
    try {
      if (!(await trialApi.browser())) await trialApi.fetchBrowser();
      await session.open();
    } catch (err) {
      session.error = String(err);
    } finally {
      fetching = false;
    }
  }
</script>

<Dialog open full label={t("preview.title")} onClose={close}>
  <div class="editor">
    <header>
      <div class="seg" role="group" aria-label={t("preview.mode")}>
        <button aria-pressed={!using} class={{ on: !using }} onclick={() => (using = false)}>{t("preview.mode.pick")}</button>
        <button aria-pressed={using} class={{ on: using }} onclick={() => (using = true)}>{t("preview.mode.use")}</button>
      </div>
      <div class="seg" role="group" aria-label={t("preview.device")}>
        {#each [false, true] as phone (phone)}
          <button aria-pressed={scene?.phone === phone} class={{ on: scene?.phone === phone }} disabled={!scene || !!failure} onclick={() => session.act({ do: "show-as", phone })}>
            {t(phone ? "preview.device.phone" : "preview.device.computer")}
          </button>
        {/each}
      </div>
      <button class="ui-btn" disabled={!scene || !!failure} onclick={() => session.act({ do: "restart" })}>{t("preview.restart")}</button>
      <span class="ui-muted status" role="status">{scene && session.busy ? t("preview.busy") : ""}</span>
      <button class="ui-btn" onclick={close}>{t("preview.close")}</button>
    </header>

    <div class="body">
      <div class="view" aria-busy={session.busy}>
        {#if failure}
          <div class="ui-card message" role="alert">
            <p>{failureText(failure)}</p>
            {#if "message" in failure && failure.message}<p class="ui-muted detail"><Pointed text={said(failure.message)} /></p>{/if}
            {#if failure.reason === "no-browser"}
              <button class="ui-btn primary" onclick={fetchBrowser} disabled={fetching}>{t(fetching ? "trial.fetching" : "trial.fetch")}</button>
              <p class="ui-muted">{t("trial.fetchHint")}</p>
            {:else if failure.reason !== "no-page"}
              <button class="ui-btn primary" onclick={() => session.open()}>{t("preview.again")}</button>
            {/if}
          </div>
        {:else if scene}
          <PreviewStage {session} {scene} {using} />
          {#if scene.full > scene.height + 1}
            <div class="pages">
              <button class="ui-btn" aria-label={t("preview.up")} title={t("preview.up")} disabled={scene.scroll <= 0} onclick={() => page(-1)}>↑</button>
              <button class="ui-btn" aria-label={t("preview.down")} title={t("preview.down")} disabled={scene.scroll + scene.height >= scene.full - 1} onclick={() => page(1)}>↓</button>
            </div>
          {/if}
        {:else}
          <p class="ui-muted opening" role="status"><span class="pulse" aria-hidden="true"></span>{t("preview.opening")}</p>
        {/if}
      </div>
      <PreviewPanel {session} {using} {working} {onView} onSend={send} />
    </div>
  </div>

  <Dialog open={asking} label={t("preview.leave")} onClose={() => (asking = false)}>
    <h2>{t("preview.leave")}</h2>
    <p>{t("preview.leaveText")}</p>
    <div class="actions">
      <button class="ui-btn primary" onclick={() => (asking = false)}>{t("preview.leaveNo")}</button>
      <button class="ui-btn" onclick={() => onClose(false)}>{t("preview.leaveYes")}</button>
    </div>
  </Dialog>
</Dialog>

<style>
  .editor { height: 100vh; display: flex; flex-direction: column; background: var(--bg); }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; padding: 10px 16px; border-bottom: 1px solid var(--border); background: var(--surface); }
  .status { flex: 1; font-size: 13px; }
  .seg { display: flex; gap: 2px; padding: 2px; border-radius: 9px; background: var(--surface-hover); }
  .seg button { all: unset; padding: 5px 13px; font-size: 13px; border-radius: 7px; cursor: pointer; }
  .seg button.on { background: var(--surface); font-weight: 500; }
  .seg button:disabled { cursor: default; opacity: 0.6; }
  .seg button:focus-visible { outline: 2px solid var(--accent); }
  .body { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) 340px; }
  .view { position: relative; min-height: 0; display: flex; flex-direction: column; padding: 20px; }
  .pages { position: absolute; right: 26px; bottom: 26px; display: flex; gap: 6px; }
  .message { margin: auto; max-width: 460px; display: flex; flex-direction: column; align-items: flex-start; gap: 12px; }
  .message p { margin: 0; line-height: 1.5; }
  .detail { font-size: 13px; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 160px; overflow: auto; }
  .opening { margin: auto; display: flex; align-items: center; gap: 10px; }
  .pulse { width: 12px; height: 12px; border-radius: 50%; background: var(--accent); animation: pulse 1.6s infinite; }
  @keyframes pulse { 50% { opacity: 0.25; } }
  h2 { font-size: 16px; margin: 0; }
  .actions { display: flex; gap: 8px; }
  @media (max-width: 820px) { .body { grid-template-columns: minmax(0, 1fr) 280px; } }
</style>
