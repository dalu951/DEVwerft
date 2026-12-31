<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { archiveApi, dayChoices, keyOf, refOf, type Amount, type ArchiveItem, type ArchiveSettings, type Page } from "#lib/archive";
  import { formatBytes } from "#lib/backup";
  import Dialog from "#lib/components/Dialog.svelte";
  import ItemRow from "#lib/components/history/ItemRow.svelte";
  import type { HarnessKind } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";

  // Aufräumregel und Papierkorb (ADR-0066). Die Regel verschiebt nur, endgültig
  // löscht allein der Mensch nach einer Rückfrage.
  let {
    agent,
    projectName,
  }: { agent: (kind: HarnessKind) => string; projectName: (path: string) => string } = $props();

  let settings = $state<ArchiveSettings | null>(null);
  let trash = $state<Page | null>(null);
  let choice = $state("never");
  let due = $state<{ days: number; amount: Amount } | null>(null);
  let purging = $state<{ items: ArchiveItem[] | null; count: number } | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  async function load() {
    const [s, page] = await Promise.all([archiveApi.settings(), archiveApi.trash()]);
    settings = s;
    trash = page;
    choice = s.after_days === null ? "never" : String(s.after_days);
  }

  async function attempt(work: () => Promise<unknown>) {
    busy = true;
    error = null;
    notice = null;
    try {
      await work();
      await load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function save(days: number | null) {
    const moved = await archiveApi.setRule(days);
    notice = days === null ? t("archive.ruleOff") : t("archive.ruleMoved", { count: moved });
  }

  /** Erst zeigen, was die Frist sofort betrifft, dann speichern. */
  async function choose() {
    if (choice === "never") return attempt(() => save(null));
    const days = Number(choice);
    busy = true;
    error = null;
    try {
      const amount = await archiveApi.due(days);
      if (amount.items > 0) {
        due = { days, amount };
        return;
      }
    } catch (err) {
      error = String(err);
      cancel();
      return;
    } finally {
      busy = false;
    }
    await attempt(() => save(days));
  }

  function cancel() {
    due = null;
    choice = settings?.after_days == null ? "never" : String(settings.after_days);
  }

  async function apply() {
    const days = due!.days;
    due = null;
    await attempt(() => save(days));
  }

  const restore = (item: ArchiveItem) =>
    attempt(async () => {
      await archiveApi.restore(refOf(item));
      notice = t("archive.restored", { title: item.summary.title || t("history.untitled") });
    });

  async function purge() {
    const { items } = purging!;
    purging = null;
    await attempt(async () => {
      const count = await archiveApi.purge(items?.map(refOf) ?? null);
      notice = t("archive.purged", { count });
    });
  }

  load().catch((err) => (error = String(err)));
</script>

{#if error}<p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>{/if}
{#if notice}<p class="notice" role="status">{notice}</p>{/if}

{#if settings && trash}
  <section class="ui-card" aria-labelledby="h-tidy">
    <h2 id="h-tidy">{t("archive.ruleTitle")}</h2>
    <p class="ui-muted">{t("archive.ruleIntro")}</p>
    <label>
      <span>{t("archive.ruleLabel")}</span>
      <select class="ui-input" bind:value={choice} onchange={choose} disabled={busy}>
        <option value="never">{t("archive.ruleNever")}</option>
        {#each dayChoices(settings.after_days) as days (days)}
          <option value={String(days)}>{t("archive.ruleDays", { count: days })}</option>
        {/each}
      </select>
    </label>
    <p class="ui-muted small">{t("archive.stored", { count: settings.amounts.history.items, size: formatBytes(settings.amounts.history.bytes) })}</p>
  </section>

  <section aria-labelledby="h-trash">
    <div class="trash-head">
      <h2 id="h-trash">{t("archive.trash")}</h2>
      {#if trash.total}
        <span class="ui-muted small">{t("archive.trashAmount", { count: trash.total, size: formatBytes(settings.amounts.trash.bytes) })}</span>
        <button class="ui-btn" disabled={busy} onclick={() => (purging = { items: null, count: trash!.total })}>{t("archive.purgeAll")}</button>
      {/if}
    </div>
    {#if trash.total === 0}
      <p class="ui-muted">{t("archive.trashEmpty")}</p>
    {:else}
      {#if trash.items.length < trash.total}<p class="ui-muted small">{t("archive.trashFirst", { count: trash.items.length })}</p>{/if}
      <ul>
        {#each trash.items as item (keyOf(item))}
          <ItemRow {item} {agent} project={projectName(item.summary.project)}>
            {#snippet actions()}
              <button class="ui-btn" disabled={busy} onclick={() => restore(item)}>{t("archive.restore")}</button>
              <button
                class="ui-btn"
                disabled={busy}
                aria-label={t("archive.purgeOne", { title: item.summary.title || t("history.untitled") })}
                onclick={() => (purging = { items: [item], count: 1 })}>{t("archive.purge")}</button>
            {/snippet}
          </ItemRow>
        {/each}
      </ul>
    {/if}
  </section>
{:else if !error}
  <p class="ui-muted">{t("common.loading")}</p>
{/if}

<Dialog open={due !== null} label={t("archive.ruleConfirm")} onClose={cancel}>
  <h2>{t("archive.ruleConfirm")}</h2>
  {#if due}<p>{t("archive.ruleDue", { count: due.amount.items, size: formatBytes(due.amount.bytes) })}</p>{/if}
  <p class="ui-muted">{t("archive.ruleSafe")}</p>
  <div class="dialog-actions">
    <button class="ui-btn" onclick={cancel}>{t("common.cancel")}</button>
    <button class="ui-btn primary" onclick={apply}>{t("archive.ruleApply")}</button>
  </div>
</Dialog>

<Dialog open={purging !== null} label={t("archive.purgeAsk")} onClose={() => (purging = null)}>
  <h2>{t("archive.purgeAsk")}</h2>
  {#if purging?.items?.length === 1}<p><strong>{purging.items[0].summary.title || t("history.untitled")}</strong></p>{/if}
  {#if purging}<p>{t("archive.purgeText", { count: purging.count })}</p>{/if}
  <p class="ui-muted">{t("archive.purgeKeeps")}</p>
  <div class="dialog-actions">
    <button class="ui-btn" onclick={() => (purging = null)}>{t("common.cancel")}</button>
    <button class="ui-btn danger" onclick={purge}>{t("archive.purge")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 15px; margin: 0 0 6px; }
  p { margin: 0 0 10px; line-height: 1.55; overflow-wrap: anywhere; }
  .small { font-size: 12px; }
  .notice { background: var(--ok-bg); color: var(--ok-fg); border-radius: 8px; padding: 10px 14px; }
  label { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin: 12px 0; font-size: 13px; }
  .trash-head { display: flex; align-items: center; gap: 12px; margin: 24px 0 8px; }
  .trash-head h2 { margin: 0; }
  .trash-head button { margin-left: auto; }
  ul { list-style: none; margin: 0; padding: 0; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; }
  .dialog-actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 14px; }
</style>
