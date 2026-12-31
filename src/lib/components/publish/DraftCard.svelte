<script lang="ts">
  // Eine Fassung, die nur sieht, wer den Link hat (ADR-0151). Von hier wird sie
  // für alle übernommen oder wieder gelöscht.
  import Dialog from "#lib/components/Dialog.svelte";
  import Qr from "#lib/components/publish/Qr.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { draftEntries, flawText, publishApi, setbackWish, type Draft, type PublishState } from "#lib/publish";

  let {
    path,
    view,
    draft,
    busy,
    onAdopt,
    onDiscard,
    onWish,
    act,
  }: {
    path: string;
    view: PublishState;
    draft: Draft;
    busy: boolean;
    onAdopt: () => void;
    onDiscard: () => void;
    onWish: (text: string) => Promise<boolean>;
    act: (work: () => Promise<void>) => Promise<void>;
  } = $props();

  let copied = $state(false);
  let phone = $state<string | null>(null);
  let asking = $state(false);
  let noted = $state(false);

  const entries = $derived(draftEntries(view, draft));

  async function copy() {
    const url = draft.url;
    if (!url) return;
    await act(() => navigator.clipboard.writeText(url));
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }

  async function togglePhone() {
    if (phone) phone = null;
    else await act(async () => void (phone = await publishApi.qr(path, true)));
  }
</script>

<section class="draft" aria-labelledby="draft-title">
  <h3 id="draft-title">{t("publish.draft.title")}</h3>
  {#if draft.ready}
    <span class="url">{draft.url?.replace(/^https?:\/\//, "")}</span>
    <div class="actions">
      <button class="ui-btn" onclick={copy}>{t(copied ? "publish.copied" : "publish.draft.copy")}</button>
      <button class="ui-btn" onclick={() => act(() => publishApi.open(path, true))}>{t("publish.draft.open")}</button>
      <button class="ui-btn" onclick={togglePhone} aria-expanded={phone !== null} disabled={busy}>{t("publish.draft.phone")}</button>
    </div>
    {#if phone}
      <Qr svg={phone} label={t("publish.draft.qr")}><p>{t("publish.draft.scan")}</p></Qr>
    {/if}
    <p><strong>{t("publish.draft.secret")}</strong> {t(view.online ? "publish.draft.before" : "publish.draft.beforeNone")}</p>
    {#if entries}<p>{entries}</p>{/if}
    {#if draft.flaw}
      {@const flaw = draft.flaw}
      <div class="notice" role="status">
        <p>{t("publish.draft.flaw", { why: flawText(flaw) })}</p>
        {#if noted}<p>{t("publish.review.noted")}</p>
        {:else}<button class="ui-btn" onclick={async () => (noted = await onWish(setbackWish(flaw)))}>{t("publish.setback.repair")}</button>{/if}
      </div>
    {:else if !draft.checked}
      <p>{t("publish.draft.unsure")}</p>
    {/if}
    {#if view.draft_newer}<p class="ui-muted">{t("publish.draft.newer")}</p>{/if}
  {:else}
    <p>{t("publish.draft.broken")}</p>
  {/if}
  <div class="actions">
    {#if draft.ready}
      <button class="ui-btn" class:primary={!draft.flaw} onclick={onAdopt} disabled={busy}>{t("publish.draft.adopt")}</button>
    {/if}
    <button class="ui-btn" onclick={() => (asking = true)} disabled={busy}>{t("publish.draft.discard")}</button>
  </div>
</section>

<Dialog open={asking} label={t("publish.draft.discardAsk")} onClose={() => (asking = false)}>
  <h2>{t("publish.draft.discardAsk")}</h2>
  <p>{t("publish.draft.discardText")}</p>
  <div class="actions">
    <button class="ui-btn danger" onclick={() => { asking = false; onDiscard(); }}>{t("publish.draft.discard")}</button>
    <button class="ui-btn" onclick={() => (asking = false)}>{t("publish.cancel")}</button>
  </div>
</Dialog>

<style>
  .draft { display: flex; flex-direction: column; gap: 10px; padding: 14px; border: 1px dashed var(--border); border-radius: 10px; }
  h2 { font-size: 17px; margin: 0; }
  h3 { font-size: 14px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  .url { font-weight: 600; overflow-wrap: anywhere; user-select: text; }
  .actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .notice { margin: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; line-height: 1.5; background: var(--warn-bg); color: var(--warn-fg); }
  :global(.dialog-panel) > p { margin-top: 12px; }
  :global(.dialog-panel) > .actions { margin-top: 18px; }
</style>
