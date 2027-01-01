<script lang="ts">
  import { filesApi, fileName, parentDir, parseFileError, type SearchResult } from "#lib/files.svelte";
  import { t } from "#lib/i18n/index.svelte";

  let {
    root,
    onOpen,
    onReplaced,
  }: {
    root: string;
    onOpen: (path: string, line: number, column: number, length: number) => void;
    onReplaced?: (paths: string[]) => void;
  } = $props();

  let query = $state("");
  let replacement = $state("");
  let showReplace = $state(false);
  let pathFilter = $state("");
  let regex = $state(false);
  let caseSensitive = $state(false);
  let wholeWord = $state(false);
  let result = $state<SearchResult | null>(null);
  let error = $state<string | null>(null);
  let replaceNote = $state<string | null>(null);
  let busy = $state(false);
  let collapsed = $state<Record<string, boolean>>({});
  let input: HTMLInputElement;
  let run = 0;

  export function focus(text?: string) {
    if (text) query = text;
    input?.focus();
    input?.select();
  }

  async function refreshSearch() {
    if (!query) {
      result = null;
      return;
    }
    const found = await filesApi.search(root, {
      query,
      regex,
      case_sensitive: caseSensitive,
      whole_word: wholeWord,
      path_filter: pathFilter,
    });
    result = found;
  }

  async function runReplace(dryRun: boolean, files?: string[]) {
    if (!query) return;
    busy = true;
    error = null;
    replaceNote = null;
    try {
      const res = await filesApi.replace(root, {
        query,
        replacement,
        case_sensitive: caseSensitive,
        regex,
        path_filter: pathFilter,
        files,
        dry_run: dryRun,
      });
      if (dryRun) {
        replaceNote = t("files.replaceDryRun", { count: res.total_replacements, files: res.files.length });
      } else {
        replaceNote = t("files.replaceDone", { count: res.total_replacements, files: res.files.length });
        onReplaced?.(res.files.map((f) => f.path));
        await refreshSearch();
      }
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  // Sucht kurz nach der letzten Eingabe neu; ältere Antworten werden verworfen.
  $effect(() => {
    const options = { query, regex, case_sensitive: caseSensitive, whole_word: wholeWord, path_filter: pathFilter };
    const id = ++run;
    if (!query) {
      result = null;
      error = null;
      replaceNote = null;
      return;
    }
    const timer = setTimeout(async () => {
      busy = true;
      try {
        const found = await filesApi.search(root, options);
        if (id === run) {
          result = found;
          error = null;
          collapsed = {};
        }
      } catch (err) {
        if (id === run) error = String(err);
      } finally {
        if (id === run) busy = false;
      }
    }, 250);
    return () => clearTimeout(timer);
  });

  function summary(found: SearchResult): string {
    const hits = t("files.hits", { count: found.total });
    const files = t("files.inFiles", { count: found.files.length });
    return found.truncated ? t("files.truncated", { hits, files }) : `${hits} ${files}`;
  }
</script>

<div class="search">
  <div class="field">
    <input
      bind:this={input}
      type="text"
      placeholder={t("files.searchPlaceholder")}
      aria-label={t("files.searchPlaceholder")}
      bind:value={query}
    />
    <div class="toggles">
      <button class={{ on: caseSensitive }} title={t("files.caseSensitive")} aria-pressed={caseSensitive} onclick={() => (caseSensitive = !caseSensitive)}>Aa</button>
      <button class={{ on: wholeWord }} title={t("files.wholeWord")} aria-pressed={wholeWord} onclick={() => (wholeWord = !wholeWord)}><u>ab</u></button>
      <button class={{ on: regex }} title={t("files.regex")} aria-pressed={regex} onclick={() => (regex = !regex)}>.*</button>
      <button class={{ on: showReplace }} title={t("files.replaceToggle")} aria-pressed={showReplace} onclick={() => (showReplace = !showReplace)}>⇄</button>
    </div>
  </div>

  {#if showReplace}
    <div class="replace-box">
      <input
        type="text"
        placeholder={t("files.replacePlaceholder")}
        aria-label={t("files.replacePlaceholder")}
        bind:value={replacement}
      />
      <div class="replace-actions">
        <button class="mini" disabled={busy || !query} onclick={() => runReplace(true)}>{t("files.replacePreview")}</button>
        <button class="mini primary-mini" disabled={busy || !query} onclick={() => runReplace(false)}>{t("files.replaceAll")}</button>
      </div>
    </div>
  {/if}

  <input type="text" class="filter" placeholder={t("files.pathFilter")} aria-label={t("files.pathFilterLabel")} bind:value={pathFilter} />

  {#if replaceNote}<p class="note ok">{replaceNote}</p>{/if}
  {#if error}
    <p class="note error">{t("files.badPattern", { error: parseFileError(error).message })}</p>
  {:else if result}
    <p class="note">{busy ? t("files.searching") : result.total ? summary(result) : t("files.noHits")}</p>
  {:else if busy}
    <p class="note">{t("files.searching")}</p>
  {/if}

  {#if result}
    <ul class="results">
      {#each result.files as file (file.path)}
        <li>
          <div class="file-row">
            <button class="file" onclick={() => (collapsed[file.path] = !collapsed[file.path])} title={file.path}>
              <span class="chev">{collapsed[file.path] ? "▸" : "▾"}</span>
              <span class="name">{fileName(file.path)}</span>
              <span class="dir">{parentDir(file.path)}</span>
              <span class="count">{file.hits.length}</span>
            </button>
            {#if showReplace}
              <button class="mini" disabled={busy} title={t("files.replaceFile")} onclick={() => runReplace(false, [file.path])}>⇄</button>
            {/if}
          </div>
          {#if !collapsed[file.path]}
            <ul>
              {#each file.hits as hit, index (index)}
                {const chars = $derived([...hit.text])}
                <li>
                  <button class="hit" onclick={() => onOpen(file.path, hit.line, hit.column, hit.length)} title={t("files.lineTitle", { line: hit.line })}>
                    <span class="ln">{hit.line}</span>
                    <span class="text">{chars.slice(0, hit.start).join("").trimStart()}<mark>{chars.slice(hit.start, hit.end).join("")}</mark>{chars.slice(hit.end).join("")}</span>
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .search { display: flex; flex-direction: column; gap: 6px; padding: 10px; min-height: 0; flex: 1; }
  .field { position: relative; }
  .field input { width: 100%; box-sizing: border-box; padding-right: 118px; }
  .toggles { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); display: flex; gap: 2px; }
  .toggles button { all: unset; cursor: pointer; font-size: 11.5px; font-family: ui-monospace, monospace; padding: 2px 5px; border-radius: 5px; color: var(--text-muted); }
  .toggles button.on { background: #18181b; color: #fff; }
  .replace-box { display: grid; gap: 4px; }
  .replace-box input { width: 100%; box-sizing: border-box; font-size: 12.5px; }
  .replace-actions { display: flex; gap: 4px; }
  .mini { all: unset; cursor: pointer; font-size: 11.5px; padding: 2px 7px; border-radius: 5px; border: 1px solid #e4e4e7; background: #fff; }
  .mini.primary-mini { background: #18181b; color: #fff; border-color: #18181b; }
  .mini:disabled { opacity: 0.5; cursor: default; }
  .filter { font-size: 12.5px; }
  .note { font-size: 12px; color: var(--text-muted); margin: 4px 2px; }
  .note.error { color: var(--err-fg); }
  .note.ok { color: var(--ok-fg); }
  .results { list-style: none; margin: 0; padding: 0; overflow: auto; flex: 1; min-height: 0; }
  .results ul { list-style: none; margin: 0; padding: 0; }
  .file-row { display: flex; align-items: center; gap: 4px; }
  .file, .hit { all: unset; box-sizing: border-box; display: flex; gap: 6px; align-items: baseline; width: 100%; cursor: pointer; padding: 3px 6px; border-radius: 6px; }
  .file { flex: 1; min-width: 0; }
  .file:hover, .hit:hover { background: #f4f4f5; }
  .file .name { font-weight: 500; white-space: nowrap; }
  .file .dir { color: var(--text-subtle); font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 1; }
  .file .count { font-size: 11px; background: var(--neutral-bg); border-radius: 999px; padding: 0 6px; color: var(--text-soft); }
  .chev { width: 10px; color: var(--text-subtle); font-size: 10px; }
  .hit { padding-left: 22px; }
  .hit .ln { color: var(--text-subtle); font-size: 11px; min-width: 26px; text-align: right; font-variant-numeric: tabular-nums; }
  .hit .text { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  mark { background: #fde68a; color: inherit; border-radius: 2px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .toggles button.on, :global(:root:not([data-theme="light"])) .mini.primary-mini { background: #fafafa; color: #09090b; border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .mini { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .file:hover, :global(:root:not([data-theme="light"])) .hit:hover, :global(:root:not([data-theme="light"])) .file .count { background: #27272a; }
    :global(:root:not([data-theme="light"])) .file .count { color: #d4d4d8; }
    :global(:root:not([data-theme="light"])) mark { background: #854d0e; }
  }
  :global(:root[data-theme="dark"]) .toggles button.on, :global(:root[data-theme="dark"]) .mini.primary-mini { background: #fafafa; color: #09090b; border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .mini { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .file:hover, :global(:root[data-theme="dark"]) .hit:hover, :global(:root[data-theme="dark"]) .file .count { background: #27272a; }
  :global(:root[data-theme="dark"]) .file .count { color: #d4d4d8; }
  :global(:root[data-theme="dark"]) mark { background: #854d0e; }
</style>
