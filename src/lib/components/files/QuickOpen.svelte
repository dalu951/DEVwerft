<script lang="ts">
  import { filesApi, fileName, fuzzyScore, parentDir } from "#lib/files.svelte";
  import { trapFocus } from "#lib/focusTrap";
  import { t } from "#lib/i18n/index.svelte";

  let { root, onOpen, onClose }: { root: string; onOpen: (path: string) => void; onClose: () => void } = $props();

  let all = $state<string[]>([]);
  let query = $state("");
  let selected = $state(0);
  let error = $state<string | null>(null);
  let panel: HTMLElement;

  // Eingabe wie „pfad:zeile“ springt gleich an die Zeile.
  const parsed = $derived.by(() => {
    const match = /^(.*?):(\d+)$/.exec(query.trim());
    return match ? { text: match[1], line: Number(match[2]) } : { text: query.trim(), line: 0 };
  });

  const matches = $derived.by(() => {
    if (!parsed.text) return all.slice(0, 50);
    const scored: { path: string; score: number }[] = [];
    for (const path of all) {
      const score = fuzzyScore(parsed.text, path);
      if (score !== null) scored.push({ path, score });
    }
    return scored.sort((a, b) => b.score - a.score).slice(0, 50).map((s) => s.path);
  });

  $effect(() => {
    const release = trapFocus(panel, () => onClose());
    filesApi.all(root).then((list) => (all = list)).catch((err) => (error = String(err)));
    return release;
  });

  $effect(() => {
    void query;
    selected = 0;
  });

  function choose(path: string | undefined) {
    if (!path) return;
    onOpen(parsed.line ? `${path}:${parsed.line}` : path);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown") {
      selected = Math.min(selected + 1, matches.length - 1);
      event.preventDefault();
    } else if (event.key === "ArrowUp") {
      selected = Math.max(selected - 1, 0);
      event.preventDefault();
    } else if (event.key === "Enter") choose(matches[selected]);
  }
</script>

<div class="backdrop" role="presentation" onclick={onClose}></div>
<div class="palette" bind:this={panel} role="dialog" aria-modal="true" aria-label={t("files.openDialog")}>
  <input
    type="text"
    placeholder={t("files.openPlaceholder")}
    aria-label={t("files.openSearch")}
    bind:value={query}
    onkeydown={keydown}
  />
  {#if error}<p class="muted">{error}</p>{/if}
  <p class="visually-hidden" role="status">{matches[selected] ?? ""}</p>
  <ul>
    {#each matches as path, index (path)}
      <li>
        <button class:selected={index === selected} onclick={() => choose(path)} onmouseenter={() => (selected = index)}>
          <span class="name">{fileName(path)}</span>
          <span class="dir">{parentDir(path)}</span>
        </button>
      </li>
    {:else}
      <li class="muted none">{all.length ? t("files.noMatch") : t("files.reading")}</li>
    {/each}
  </ul>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(9, 9, 11, .25); z-index: 40; }
  .palette { position: fixed; top: 80px; left: 50%; transform: translateX(-50%); width: min(620px, 90vw); z-index: 41; background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; box-shadow: 0 20px 50px rgba(0, 0, 0, .18); overflow: hidden; }
  input { width: 100%; box-sizing: border-box; border: 0 !important; border-bottom: 1px solid #e4e4e7 !important; border-radius: 0 !important; padding: 14px 16px !important; font-size: 15px; outline-offset: -2px; }
  ul { list-style: none; margin: 0; padding: 6px; max-height: 380px; overflow: auto; }
  button { all: unset; box-sizing: border-box; display: flex; gap: 10px; align-items: baseline; width: 100%; padding: 7px 10px; border-radius: 8px; cursor: pointer; }
  button.selected { background: #f4f4f5; }
  .name { font-weight: 500; white-space: nowrap; }
  .dir { color: var(--text-subtle); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .none { padding: 10px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .palette { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) input { border-color: #27272a !important; }
    :global(:root:not([data-theme="light"])) button.selected { background: #27272a; }
  }
  :global(:root[data-theme="dark"]) .palette { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) input { border-color: #27272a !important; }
  :global(:root[data-theme="dark"]) button.selected { background: #27272a; }
</style>
