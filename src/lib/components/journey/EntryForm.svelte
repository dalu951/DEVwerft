<script lang="ts">
  // Einen Eintrag berichtigen oder löschen (ADR-0134).
  import { untrack } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { takeFocus } from "#lib/focusTrap";
  import { t } from "#lib/i18n/index.svelte";
  import { attachedText, changes, fixed, isLong, nameOf, options, recordsApi, show, titleOf, toInput, visible, type Entry, type Table } from "#lib/records";

  let {
    path,
    table,
    entry,
    working,
    dirty = $bindable(),
    onBack,
    onDone,
  }: {
    path: string;
    table: Table;
    entry: Entry;
    working: boolean;
    dirty: boolean;
    onBack: () => void;
    onDone: (what: "changed" | "deleted") => void;
  } = $props();

  const fields = $derived(visible(table));
  const title = $derived(titleOf(table, entry.cells));
  const target = $derived({ table: table.name, id: entry.id, seal: entry.seal });
  // Je Eintrag entsteht das Formular neu, deshalb zählt nur der Anfangswert.
  let draft = $state<Record<string, string>>(untrack(() => Object.fromEntries(table.columns.map((c, at) => [c.name, toInput(c, entry.cells[at])]))));
  let busy = $state(false);
  let error = $state<string | null>(null);
  /** Was beim Löschen mitginge. `null`, solange nicht gefragt wird. */
  let attached = $state<Record<string, number> | null>(null);

  const values = $derived(changes(table, entry, draft));
  const changed = $derived(Object.keys(values).length > 0);
  $effect(() => {
    dirty = changed;
  });

  async function act(work: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    act(async () => {
      await recordsApi.change(path, target, values);
      onDone("changed");
    });
  }

  const ask = () => act(async () => void (attached = await recordsApi.attached(path, target)));

  function remove() {
    attached = null;
    act(async () => {
      await recordsApi.remove(path, target);
      onDone("deleted");
    });
  }
</script>

<div class="top"><button class="ui-btn" onclick={onBack} {@attach takeFocus}>← {t("records.back")}</button></div>
<form class="ui-card" onsubmit={save} aria-label={title}>
  <h2>{title}</h2>
  {#each fields as { column, at } (column.name)}
    {const cell = $derived(entry.cells[at])}
    {const id = $derived(`record-${at}`)}
    <div class="field">
      {#if fixed(column, cell)}
        <span class="name">{nameOf(column.name)}</span>
        <p class="value">{show(column, cell)}</p>
        <span class="ui-muted small">{t(cell.cut ? "records.tooLong" : "records.fixed")}</span>
      {:else}
        <label class="name" for={id}>{nameOf(column.name)}</label>
        {#if column.kind === "flag" || column.kind === "choice"}
          <select {id} bind:value={draft[column.name]} disabled={working || busy}>
            {#each options(column, cell) as option (option.value)}<option value={option.value}>{option.text}</option>{/each}
          </select>
        {:else if isLong(column, cell)}
          <textarea {id} rows="4" bind:value={draft[column.name]} disabled={working || busy}></textarea>
        {:else}
          <input {id} type="text" inputmode={column.kind === "number" ? "decimal" : undefined} bind:value={draft[column.name]} disabled={working || busy} />
        {/if}
      {/if}
    </div>
  {/each}
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  <div class="actions">
    <button class="ui-btn primary" disabled={working || busy || !changed}>{t(busy ? "records.saving" : "records.save")}</button>
    <span class="grow"></span>
    <button type="button" class="ui-btn danger" onclick={ask} disabled={working || busy}>{t("records.delete")}</button>
  </div>
</form>

<Dialog open={attached !== null} label={t("records.deleteAsk", { name: title })} onClose={() => (attached = null)}>
  <h2>{t("records.deleteAsk", { name: title })}</h2>
  <p>{t("records.deleteText")}</p>
  {#if attached && Object.keys(attached).length}<p class="more">{t("records.deleteMore", { list: attachedText(attached) })}</p>{/if}
  <div class="actions">
    <button class="ui-btn danger" onclick={remove}>{t("records.delete")}</button>
    <button class="ui-btn" onclick={() => (attached = null)}>{t("records.cancel")}</button>
  </div>
</Dialog>

<style>
  form { width: min(640px, 100%); box-sizing: border-box; display: flex; flex-direction: column; gap: 16px; }
  h2 { font-size: 16px; margin: 0; overflow-wrap: anywhere; }
  p { line-height: 1.55; }
  .field { display: flex; flex-direction: column; gap: 5px; }
  .field input, .field select { width: 100%; box-sizing: border-box; }
  .name { font-weight: 500; }
  .value { margin: 0; white-space: pre-wrap; overflow-wrap: anywhere; max-height: 240px; overflow: auto; }
  .small { font-size: 12px; }
  .more { font-weight: 500; }
  .notice { margin: 0; }
  .actions { display: flex; gap: 8px; }
  .grow { flex: 1; }
</style>
