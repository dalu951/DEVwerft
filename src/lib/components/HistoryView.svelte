<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { invoke } from "#lib/tauri";
  import { archiveApi, keyOf, refOf, searchWords, type ArchiveItem } from "#lib/archive";
  import ItemRow from "#lib/components/history/ItemRow.svelte";
  import Reader from "#lib/components/history/Reader.svelte";
  import TerminalOffers from "#lib/components/history/TerminalOffers.svelte";
  import TidyPanel from "#lib/components/history/TidyPanel.svelte";
  import { handover, type Handover } from "#lib/handover.svelte";
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { workspace, type ProjectView } from "#lib/projects.svelte";
  import { takeFocus } from "#lib/focusTrap";

  // Alle Sitzungen und Abläufe suchen, nachlesen, fortsetzen und aufräumen (ADR-0066).
  let { project, onNavigate }: { project: ProjectView; onNavigate: (section: "Sitzungen") => void } = $props();

  const PAGE = 50;
  type Tab = "search" | "terminal" | "tidy";

  let tab = $state<Tab>("search");
  let query = $state("");
  let everywhere = $state(false);
  let limit = $state(PAGE);
  let items = $state<ArchiveItem[] | null>(null);
  let total = $state(0);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let opened = $state<ArchiveItem | null>(null);
  let discarded = $state<ArchiveItem | null>(null);
  let busy = $state(false);
  let harnesses = $state<HarnessInfo[]>([]);
  /** Zählt hoch, wenn sich der Verlauf geändert hat. */
  let version = $state(0);
  let place = 0;

  const searching = $derived(searchWords(query).length > 0);
  const agent = (kind: HarnessKind) => harnesses.find((h) => h.kind === kind)?.label ?? kind;
  const known = (path: string) => workspace.projects.find((p) => p.path === path) ?? null;
  const projectName = (path: string) => known(path)?.name ?? path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  const blocked = $derived(
    opened && !known(opened.summary.project) ? t("archive.unknownProject", { path: opened.summary.project }) : null,
  );
  const canHandOver = $derived(!!opened && harnesses.some((h) => h.installed && h.kind !== opened!.summary.harness));

  invoke<HarnessInfo[]>("harnesses").then(
    (list) => (harnesses = list),
    () => {}, // Ohne Backend (z. B. im Browser) bleiben die Kurznamen.
  );

  $effect(() => {
    if (tab !== "search") return;
    const text = query.trim();
    const scope = everywhere ? null : project.path;
    const count = limit;
    const wanted = searching;
    void version;
    let current = true;
    // Beim Tippen kurz warten, damit nicht jeder Buchstabe eine Suche startet.
    const timer = setTimeout(
      async () => {
        loading = true;
        try {
          if (wanted) {
            const found = await archiveApi.search(text, scope);
            if (!current) return;
            total = found.length;
            items = found.slice(0, count);
          } else {
            const page = await archiveApi.list(scope, count);
            if (!current) return;
            total = page.total;
            items = page.items;
          }
          error = null;
        } catch (err) {
          if (!current) return;
          error = String(err);
          items ??= [];
        } finally {
          if (current) loading = false;
        }
      },
      wanted ? 200 : 0,
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  });

  // Neue Suche oder anderer Umfang: wieder von oben.
  function fresh() {
    limit = PAGE;
    discarded = null;
  }

  function open(item: ArchiveItem) {
    place = window.scrollY;
    opened = item;
    discarded = null;
    window.scrollTo({ top: 0 });
  }

  function close() {
    opened = null;
    requestAnimationFrame(() => window.scrollTo({ top: place }));
  }

  async function attempt(work: () => Promise<unknown>) {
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

  const discard = (item: ArchiveItem) =>
    attempt(async () => {
      await archiveApi.discard(refOf(item));
      if (opened) close();
      discarded = item;
      version += 1;
    });

  const undo = (item: ArchiveItem) =>
    attempt(async () => {
      await archiveApi.restore(refOf(item));
      discarded = null;
      version += 1;
    });

  /** Weiter geht es in „Sitzungen“, im Projekt des Eintrags. */
  async function goOn(path: string, what: Handover) {
    const target = known(path);
    if (!target) return;
    handover.set(path, what);
    onNavigate("Sitzungen");
    await workspace.activate(target.id);
  }

  const resume = (item: ArchiveItem) =>
    attempt(async () => {
      if (item.kind === "session") await goOn(item.summary.project, { kind: "open", summary: item.summary });
    });

  const handOver = (item: ArchiveItem) =>
    attempt(async () => {
      const { project, from, brief } = await archiveApi.handoff(refOf(item), i18n.locale);
      await goOn(project, { kind: "brief", brief, from });
    });

  function show(next: Tab) {
    tab = next;
    opened = null;
    discarded = null;
    error = null;
  }
</script>

<header>
  <div>
    <h1>{t("archive.title")}</h1>
    <p class="ui-muted">{t("archive.intro")}</p>
  </div>
  <div class="segments" role="tablist" aria-label={t("archive.tabs")}>
    <button role="tab" aria-selected={tab === "search"} class={{ active: tab === "search" }} onclick={() => show("search")}>{t("archive.tabSearch")}</button>
    <button role="tab" aria-selected={tab === "terminal"} class={{ active: tab === "terminal" }} onclick={() => show("terminal")}>{t("archive.tabTerminal")}</button>
    <button role="tab" aria-selected={tab === "tidy"} class={{ active: tab === "tidy" }} onclick={() => show("tidy")}>{t("archive.tabTidy")}</button>
  </div>
</header>

{#if error}<p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>{/if}

{#if opened}
  {const item = $derived(opened)}
  <Reader
    {item}
    query={tab === "search" ? query : ""}
    {agent}
    {blocked}
    {canHandOver}
    {busy}
    onback={close}
    onresume={() => resume(item)}
    onhandover={() => handOver(item)}
    onremove={() => discard(item)}
  />
{:else if tab === "terminal"}
  <TerminalOffers project={project.path} {agent} onopen={(summary) => open({ kind: "session", summary, size: 0, snippet: [] })} />
{:else if tab === "tidy"}
  <TidyPanel {agent} {projectName} />
{:else}
  <div class="search">
    <input class="ui-input" type="search" {@attach takeFocus} placeholder={t("archive.placeholder")} aria-label={t("archive.search")} bind:value={query} oninput={fresh} />
    <select class="ui-input" aria-label={t("archive.scope")} bind:value={everywhere} onchange={fresh}>
      <option value={false}>{t("archive.thisProject")}</option>
      <option value={true}>{t("archive.allProjects")}</option>
    </select>
  </div>
  {#if discarded}
    {const item = $derived(discarded)}
    <div class="undo" role="status">
      <span>{t("archive.discarded", { title: item.summary.title || t("history.untitled") })}</span>
      <button class="ui-btn" onclick={() => undo(item)} disabled={busy}>{t("archive.undo")}</button>
    </div>
  {/if}
  <p class="ui-muted count" aria-live="polite">
    {#if items === null || loading}{t(searching ? "archive.searching" : "common.loading")}{:else}{t(searching ? "archive.hits" : "archive.count", { count: total })}{/if}
  </p>
  {#if items?.length}
    <ul>
      {#each items as item (keyOf(item))}
        <ItemRow {item} {agent} project={everywhere ? projectName(item.summary.project) : null} onopen={() => open(item)}>
          {#snippet actions()}
            {#if item.summary.status !== "running"}
              <button class="ui-btn quiet" disabled={busy} aria-label={t("history.remove", { title: item.summary.title })} onclick={() => discard(item)}>{t("common.remove")}</button>
            {/if}
          {/snippet}
        </ItemRow>
      {/each}
    </ul>
    {#if items.length < total}
      <button class="ui-btn more" onclick={() => (limit += PAGE)} disabled={loading}>{t("archive.more")}</button>
    {/if}
  {:else if items && !loading && !error}
    <p class="ui-muted">{t(searching ? "archive.noHits" : "archive.empty")}</p>
  {/if}
{/if}

<style>
  header { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; flex-wrap: wrap; margin-bottom: 16px; }
  h1 { font-size: 22px; margin: 0 0 4px; }
  p { margin: 0; line-height: 1.55; }
  .segments { display: flex; background: var(--surface-hover); border-radius: 8px; padding: 3px; gap: 2px; font-size: 13px; }
  .segments button { font: inherit; color: inherit; background: none; border: 0; padding: 4px 10px; border-radius: 6px; cursor: pointer; white-space: nowrap; }
  .segments button.active { background: var(--bg); font-weight: 500; }
  .search { display: flex; gap: 10px; }
  .search input { flex: 1; min-width: 0; }
  .count { font-size: 12px; margin: 12px 0 8px; }
  .undo { display: flex; align-items: center; justify-content: space-between; gap: 12px; background: var(--neutral-bg); color: var(--neutral-fg); border-radius: 8px; padding: 8px 14px; margin-top: 12px; }
  .undo span { overflow: hidden; text-overflow: ellipsis; }
  ul { list-style: none; margin: 0; padding: 0; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; }
  .quiet { font-size: 12px; padding: 4px 8px; border-color: transparent; background: transparent; color: var(--text-muted); }
  .more { display: block; margin: 14px auto; }
</style>
