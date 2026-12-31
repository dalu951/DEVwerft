<script lang="ts">
  // Die Einträge auf dem eigenen Server und ihre Kopien (ADR-0165). Der Server wird
  // erst gefragt, wenn jemand die Kopien ansehen will.
  import { untrack } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { formatStand } from "#lib/backup";
  import { said, t } from "#lib/i18n/index.svelte";
  import { copiesText, copyLine, publishApi, type CopyList, type CopyRow, type PublishState } from "#lib/publish";

  let {
    path,
    view,
    busy,
    onChange,
  }: {
    path: string;
    view: PublishState;
    busy: boolean;
    onChange: (next: PublishState) => void;
  } = $props();

  let open = $state(false);
  let list = $state<CopyList | null>(null);
  let loading = $state(false);
  let asking = $state<CopyRow | null>(null);
  let done = $state<number | null>(null);
  let error = $state<string | null>(null);

  const news = $derived(copiesText(view.copies, view.online));
  const here = $derived(!!list?.rows.some((row) => row.here));

  async function run(work: () => Promise<void>) {
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    }
  }

  async function load() {
    loading = true;
    await run(async () => void (list = await publishApi.copies(path)));
    loading = false;
  }

  // Kam im Hintergrund eine Kopie auf diesen Rechner oder endete eine Übertragung, steht das gleich da.
  $effect(() => {
    void view.copies.checked_at;
    if (!busy && untrack(() => open && !loading)) untrack(load);
  });

  function toggle(details: HTMLDetailsElement) {
    open = details.open;
    if (open && !list) load();
  }

  async function restore() {
    const row = asking;
    asking = null;
    if (!row) return;
    done = null;
    await run(async () => {
      onChange(await publishApi.restoreCopy(path, (row.there ?? row.here)!, !!row.there));
      done = row.at;
    });
    await load();
  }

  /** Klappt es nicht, soll das Häkchen wieder zeigen, was gilt. */
  async function keepHere(box: HTMLInputElement) {
    await run(async () => onChange(await publishApi.copiesHere(path, box.checked)));
    box.checked = !view.copies.only_there;
    if (box.checked) await load();
  }

  async function clear() {
    await run(() => publishApi.clearCopies(path));
    await load();
  }
</script>

<section aria-labelledby="entries-title">
  <h3 id="entries-title">{t("publish.copies.title")}</h3>
  {#if news.ok}<p class="ui-muted">{news.text}</p>
  {:else}<div class="notice warn" role="status">{news.text}</div>{/if}
  {#if done}<div class="notice good" role="status">{t("publish.copies.done", { time: formatStand(done) })}</div>{/if}
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

  <details ontoggle={(e) => toggle(e.currentTarget)}>
    <summary>{t("publish.copies.show")}</summary>
    <div class="inside">
      {#if list?.unreachable}<div class="notice warn" role="status"><Pointed text={said(list.unreachable)} /></div>{/if}
      {#if loading && !list}<p class="ui-muted" role="status">{t("publish.copies.loading")}</p>
      {:else if list && !list.rows.length && !list.unreachable}<p class="ui-muted">{t("publish.copies.empty")}</p>
      {:else if list}
        <ul>
          {#each list.rows as row (`${row.there}/${row.here}`)}
            <li>
              <span class="grow">{formatStand(row.at)} <span class="ui-muted small">{copyLine(row)}</span></span>
              <button class="ui-btn" onclick={() => (asking = row)} disabled={busy} aria-label={t("publish.copies.backLabel", { time: formatStand(row.at) })}>{t("publish.copies.back")}</button>
            </li>
          {/each}
        </ul>
      {/if}
      <p class="ui-muted small">{t("publish.copies.rule")}</p>
      <div>
        <label class="choice"><input type="checkbox" checked={!view.copies.only_there} onchange={(e) => keepHere(e.currentTarget)} /> {t("publish.copies.keepHere")}</label>
        <p class="ui-muted small hint">{t("publish.copies.keepHereHint")}</p>
      </div>
      {#if view.copies.only_there && here}
        <button class="ui-btn" onclick={clear} disabled={busy}>{t("publish.copies.clear")}</button>
      {/if}
    </div>
  </details>
</section>

<Dialog open={asking !== null} label={t("publish.copies.ask")} onClose={() => (asking = null)}>
  {#if asking}
    <h2>{t("publish.copies.ask")}</h2>
    <p>{t("publish.copies.askWhat", { time: formatStand(asking.at) })}</p>
    <p>{t("publish.copies.askSafe")}</p>
    <p>{t("publish.copies.askPause")}</p>
    <div class="actions">
      <button class="ui-btn primary" onclick={restore}>{t("publish.copies.go")}</button>
      <button class="ui-btn" onclick={() => (asking = null)}>{t("publish.cancel")}</button>
    </div>
  {/if}
</Dialog>

<style>
  section { display: flex; flex-direction: column; gap: 10px; padding-top: 14px; border-top: 1px solid var(--border); }
  h2 { font-size: 17px; margin: 0; }
  h3 { font-size: 14px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  .notice { margin: 0; line-height: 1.5; overflow-wrap: anywhere; }
  .good { background: var(--ok-bg); color: var(--ok-fg); }
  .warn { background: var(--warn-bg); color: var(--warn-fg); }
  summary { cursor: pointer; font-weight: 500; }
  .inside { display: flex; flex-direction: column; align-items: flex-start; gap: 12px; margin-top: 10px; }
  ul { list-style: none; margin: 0; padding: 0; width: 100%; }
  li { display: flex; align-items: center; gap: 12px; padding: 6px 0; }
  .grow { flex: 1; min-width: 0; }
  .grow .small { display: block; }
  .small { font-size: 12px; }
  .choice { display: flex; gap: 8px; align-items: center; }
  .hint { margin: 4px 0 0 24px; }
  .actions { display: flex; gap: 10px; margin-top: 18px; }
  :global(.dialog-panel) > p { margin-top: 12px; }
</style>
