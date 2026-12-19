<script lang="ts">
  import { filesApi, fileName, parentDir, type SearchResult } from "$lib/files.svelte";
  import { t } from "$lib/i18n/index.svelte";

  let {
    root,
    onOpen,
  }: { root: string; onOpen: (path: string, line: number, column: number, length: number) => void } = $props();

  let query = $state("");
  let pathFilter = $state("");
  let regex = $state(false);
  let caseSensitive = $state(false);
  let wholeWord = $state(false);
  let result = $state<SearchResult | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let collapsed = $state<Record<string, boolean>>({});
  let input: HTMLInputElement;
  let run = 0;

  export function focus(text?: string) {
    if (text) query = text;
    input?.focus();
    input?.select();
  }

  // Sucht kurz nach der letzten Eingabe neu; ältere Antworten werden verworfen.
  $effect(() => {
    const options = { query, regex, case_sensitive: caseSensitive, whole_word: wholeWord, path_filter: pathFilter };
    const id = ++run;
    if (!query) {
      result = null;
      error = null;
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
      <button class:on={caseSensitive} title={t("files.caseSensitive")} aria-pressed={caseSensitive} onclick={() => (caseSensitive = !caseSensitive)}>Aa</button>
      <button class:on={wholeWord} title={t("files.wholeWord")} aria-pressed={wholeWord} onclick={() => (wholeWord = !wholeWord)}><u>ab</u></button>
      <button class:on={regex} title={t("files.regex")} aria-pressed={regex} onclick={() => (regex = !regex)}>.*</button>
    </div>
  </div>
  <input type="text" class="filter" placeholder={t("files.pathFilter")} aria-label={t("files.pathFilterLabel")} bind:value={pathFilter} />

  {#if error}
    <p class="note error">{t("files.badPattern", { error: error.replace(/^Ungültiger Suchausdruck: /, "") })}</p>
  {:else if result}
    <p class="note">{busy ? t("files.searching") : result.total ? summary(result) : t("files.noHits")}</p>
  {:else if busy}
    <p class="note">{t("files.searching")}</p>
  {/if}

  {#if result}
    <ul class="results">
      {#each result.files as file (file.path)}
        <li>
          <button class="file" onclick={() => (collapsed[file.path] = !collapsed[file.path])} title={file.path}>
            <span class="chev">{collapsed[file.path] ? "▸" : "▾"}</span>
            <span class="name">{fileName(file.path)}</span>
            <span class="dir">{parentDir(file.path)}</span>
            <span class="count">{file.hits.length}</span>
          </button>
          {#if !collapsed[file.path]}
            <ul>
              {#each file.hits as hit, index (index)}
                {@const chars = [...hit.text]}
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
  .field input { width: 100%; box-sizing: border-box; padding-right: 92px; }
  .toggles { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); display: flex; gap: 2px; }
  .toggles button { all: unset; cursor: pointer; font-size: 11.5px; font-family: ui-monospace, monospace; padding: 2px 5px; border-radius: 5px; color: #71717a; }
  .toggles button.on { background: #18181b; color: #fff; }
  .filter { font-size: 12.5px; }
  .note { font-size: 12px; color: #71717a; margin: 4px 2px; }
  .note.error { color: #b91c1c; }
  .results { list-style: none; margin: 0; padding: 0; overflow: auto; flex: 1; min-height: 0; }
  .results ul { list-style: none; margin: 0; padding: 0; }
  .file, .hit { all: unset; box-sizing: border-box; display: flex; gap: 6px; align-items: baseline; width: 100%; cursor: pointer; padding: 3px 6px; border-radius: 6px; }
  .file:hover, .hit:hover { background: #f4f4f5; }
  .file .name { font-weight: 500; white-space: nowrap; }
  .file .dir { color: #a1a1aa; font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 1; }
  .file .count { font-size: 11px; background: #f4f4f5; border-radius: 999px; padding: 0 6px; color: #52525b; }
  .chev { width: 10px; color: #a1a1aa; font-size: 10px; }
  .hit { padding-left: 22px; }
  .hit .ln { color: #a1a1aa; font-size: 11px; min-width: 26px; text-align: right; font-variant-numeric: tabular-nums; }
  .hit .text { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  mark { background: #fde68a; color: inherit; border-radius: 2px; }
  @media (prefers-color-scheme: dark) {
    .toggles button.on { background: #fafafa; color: #09090b; }
    .file:hover, .hit:hover, .file .count { background: #27272a; }
    .file .count { color: #d4d4d8; }
    mark { background: #854d0e; }
  }
</style>
