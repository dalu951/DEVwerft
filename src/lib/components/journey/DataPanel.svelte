<script lang="ts">
  // Einträge des Produkts ansehen, suchen und berichtigen (ADR-0134). Alles
  // bleibt an diesem Rechner, nichts davon gelangt in einen Auftrag.
  import { tick } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import EntryForm from "#lib/components/journey/EntryForm.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { formatNumber, t } from "#lib/i18n/index.svelte";
  import { PAGE, nameOf, rangeText, recordsApi, show, titleOf, visible, type Entry, type Page, type Table } from "#lib/records";

  let {
    path,
    working,
    onRestore,
  }: {
    path: string;
    /** Solange ein Agent arbeitet, lässt sich nichts ändern. */
    working: boolean;
    /** Führt zu den Datenkopien. `null`, solange es keine gibt. */
    onRestore: (() => void) | null;
  } = $props();

  let open = $state(false);
  let tables = $state<Table[] | null>(null);
  let name = $state("");
  let search = $state("");
  let sort = $state<string | null>(null);
  let descending = $state(false);
  let from = $state(0);
  let page = $state<Page | null>(null);
  let entry = $state<Entry | null>(null);
  let done = $state<"changed" | "deleted" | null>(null);
  let error = $state<string | null>(null);
  let dirty = $state(false);
  /** Was nach dem Verwerfen geschieht. */
  let leaving = $state<(() => void) | null>(null);
  let list = $state<HTMLElement | null>(null);
  let asked = 0;
  let typing: ReturnType<typeof setTimeout> | undefined;

  const table = $derived(tables?.find((x) => x.name === name) ?? null);
  const columns = $derived(table ? visible(table) : []);

  async function start() {
    open = true;
    tables = page = entry = done = error = null;
    search = "";
    await reload();
  }

  /** Holt auch die Tabellen neu, denn ein Agent kann sie umgebaut haben. */
  async function reload() {
    try {
      tables = await recordsApi.tables(path);
      if (!tables.some((x) => x.name === name)) choose(tables.find((x) => x.entries)?.name ?? tables[0]?.name ?? "");
      else await load();
    } catch (err) {
      error = String(err);
    }
  }

  function choose(next: string) {
    name = next;
    sort = null;
    descending = false;
    search = "";
    from = 0;
    page = null;
    if (next) load();
  }

  async function load() {
    const turn = ++asked;
    try {
      let found = await recordsApi.page(path, { table: name, search, sort, descending, from });
      // Nach dem Löschen kann die letzte Seite leer sein.
      if (turn === asked && !found.lines.length && found.total) {
        from = Math.floor((found.total - 1) / PAGE) * PAGE;
        found = await recordsApi.page(path, { table: name, search, sort, descending, from });
      }
      if (turn !== asked) return;
      page = found;
      error = null;
    } catch (err) {
      if (turn === asked) error = String(err);
    }
  }

  function typed() {
    clearTimeout(typing);
    typing = setTimeout(() => {
      from = 0;
      load();
    }, 250);
  }

  function order(column: string) {
    if (sort !== column) [sort, descending] = [column, false];
    else if (!descending) descending = true;
    else [sort, descending] = [null, false];
    from = 0;
    load();
  }

  function turnTo(next: number) {
    from = next;
    load();
    list?.scrollTo({ top: 0 });
  }

  async function edit(id: string) {
    done = error = null;
    try {
      entry = await recordsApi.entry(path, name, id);
    } catch (err) {
      error = String(err);
      await load();
    }
  }

  async function back(what: "changed" | "deleted" | null = null) {
    const id = entry?.id;
    entry = null;
    dirty = false;
    done = what;
    if (what) await reload();
    // Der berichtigte Tippfehler passt nicht mehr zur Suche danach.
    if (what && search && page?.total === 0) {
      search = "";
      from = 0;
      await load();
    }
    await tick();
    // Zurück an die Stelle, an der man war.
    (list?.querySelector<HTMLElement>(`[data-entry="${id}"]`) ?? list)?.focus();
  }

  function leave(then: () => void) {
    if (dirty) leaving = then;
    else then();
  }

  function close() {
    clearTimeout(typing);
    asked++;
    open = dirty = false;
    entry = null;
  }

  /** Escape führt vom Eintrag erst zur Liste. */
  const escape = () => leave(entry ? () => back() : close);

  function restore() {
    close();
    onRestore?.();
  }
</script>

<section class="ui-card" aria-labelledby="records-title">
  <h2 id="records-title">{t("records.title")}</h2>
  <p class="ui-muted">{t("records.intro")}</p>
  <div><button class="ui-btn" onclick={start}>{t("records.open")}</button></div>
</section>

<Dialog {open} label={t("records.title")} onClose={escape} full>
  <div class="records">
    <header>
      <h2>{t("records.title")}</h2>
      {#if tables && tables.length > 1 && !entry}
        <select aria-label={t("records.which")} value={name} onchange={(e) => ((done = null), choose(e.currentTarget.value))}>
          {#each tables as x (x.name)}<option value={x.name}>{nameOf(x.name)} ({formatNumber(x.entries)})</option>{/each}
        </select>
      {/if}
      <span class="grow"></span>
      <button class="ui-btn" onclick={() => leave(close)}>{t("records.close")}</button>
    </header>

    <div class="body" tabindex="-1" bind:this={list}>
      {#if working}<div class="notice info" role="status">{t("records.working")}</div>{/if}
      {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
      {#if done}
        <div class="notice ok" role="status">
          {t(`records.${done}`)}
          {#if onRestore}<button class="ui-btn" onclick={restore}>{t("records.restore")}</button>{/if}
        </div>
      {/if}

      {#if entry && table}
        {#key entry}
          <EntryForm {path} {table} {entry} {working} bind:dirty onBack={() => leave(() => back())} onDone={back} />
        {/key}
      {:else if table}
        <div class="tools">
          <input type="search" bind:value={search} oninput={typed} placeholder={t("records.search")} aria-label={t("records.search")} />
          {#if !table.editable}<span class="ui-muted">{t("records.viewOnly")}</span>{/if}
        </div>
        {#if page?.lines.length}
          <div class="scroll">
            <table>
              <thead>
                <tr>
                  {#each columns as { column } (column.name)}
                    <th aria-sort={sort === column.name ? (descending ? "descending" : "ascending") : "none"}>
                      <button onclick={() => order(column.name)} title={t("records.sort", { name: nameOf(column.name) })}>
                        {nameOf(column.name)}<span aria-hidden="true">{sort === column.name ? (descending ? " ↓" : " ↑") : ""}</span>
                      </button>
                    </th>
                  {/each}
                  {#if table.editable}<th class="end"><span class="visually-hidden">{t("records.actions")}</span></th>{/if}
                </tr>
              </thead>
              <tbody>
                {#each page.lines as line, i (line.id ?? i)}
                  <tr>
                    {#each columns as { column, at } (column.name)}
                      <td class={{ number: column.kind === "number" }}>{show(column, line.cells[at])}</td>
                    {/each}
                    {#if line.id !== null}
                      {const id = $derived(line.id)}
                      <td class="end">
                        <button class="ui-btn" data-entry={id} aria-label={t("records.editName", { name: titleOf(table, line.cells) })} onclick={() => edit(id)}>{t("records.edit")}</button>
                      </td>
                    {/if}
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {:else if page}
          <p class="ui-muted">{t(search.trim() ? "records.noMatch" : "records.empty")}</p>
        {:else if !error}
          <p class="ui-muted" role="status">{t("common.loading")}</p>
        {/if}
        {#if page}
          <div class="pager">
            <span class="ui-muted" role="status">{rangeText(from, page)}</span>
            {#if page.total > PAGE}
              <button class="ui-btn" onclick={() => turnTo(Math.max(0, from - PAGE))} disabled={from === 0}>{t("records.previous")}</button>
              <button class="ui-btn" onclick={() => turnTo(from + PAGE)} disabled={from + PAGE >= page.total}>{t("records.next")}</button>
            {/if}
          </div>
        {/if}
      {:else if tables}
        <p class="ui-muted">{t("records.empty")}</p>
      {:else if !error}
        <p class="ui-muted" role="status">{t("common.loading")}</p>
      {/if}
    </div>
  </div>

  <Dialog open={leaving !== null} label={t("records.discard")} onClose={() => (leaving = null)}>
    <h2>{t("records.discard")}</h2>
    <p>{t("records.discardText")}</p>
    <div class="actions">
      <button class="ui-btn primary" onclick={() => (leaving = null)}>{t("records.discardNo")}</button>
      <button
        class="ui-btn"
        onclick={() => {
          const then = leaving;
          leaving = null;
          then?.();
        }}>{t("records.discardYes")}</button
      >
    </div>
  </Dialog>
</Dialog>

<style>
  section { display: flex; flex-direction: column; gap: 12px; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; line-height: 1.55; }
  .records { height: 100vh; display: flex; flex-direction: column; background: var(--bg); }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 14px; padding: 10px 20px; border-bottom: 1px solid var(--border); background: var(--surface); }
  .grow { flex: 1; }
  .body { flex: 1; min-height: 0; overflow: auto; padding: 20px; display: flex; flex-direction: column; gap: 14px; outline: none; }
  .tools { display: flex; align-items: center; gap: 14px; }
  .tools input { width: min(360px, 100%); }
  .scroll { overflow-x: auto; flex-shrink: 0; border: 1px solid var(--border); border-radius: 12px; }
  table { border: 0; }
  th button { all: unset; cursor: pointer; white-space: nowrap; }
  th button:hover { color: var(--text); }
  td { max-width: 340px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; vertical-align: middle; }
  tbody tr:last-child td { border-bottom: 0; }
  .number { font-variant-numeric: tabular-nums; }
  /* Der Knopf bleibt sichtbar, auch wenn viele Spalten zur Seite scrollen. */
  .end { position: sticky; right: 0; width: 1px; text-align: right; }
  td.end { background: var(--surface); }
  .pager { display: flex; align-items: center; gap: 10px; }
  .pager span { margin-right: auto; }
  .notice { margin: 0; display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .info { background: var(--accent-soft); }
  .actions { display: flex; gap: 8px; margin-top: 14px; }
</style>
