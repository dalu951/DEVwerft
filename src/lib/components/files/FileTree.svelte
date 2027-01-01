<script lang="ts">
  import type { Attachment } from "svelte/attachments";
  import { fileName, parentDir, type Entry } from "#lib/files.svelte";
  import type { ChangeKind } from "#lib/git";
  import { t } from "#lib/i18n/index.svelte";

  // Dateibaum der Seitenleiste mit Inline-Anlegen, Umbenennen und Löschen.
  let {
    children,
    expanded,
    selectedPath,
    activePath,
    gitState,
    isDirty,
    onToggle,
    onEnsureExpanded,
    onCreate,
    onRename,
    onDelete,
  }: {
    children: Record<string, Entry[]>;
    expanded: Record<string, boolean>;
    selectedPath: string | null;
    activePath: string | null;
    gitState: Record<string, ChangeKind>;
    isDirty: (path: string) => boolean;
    onToggle: (entry: Entry) => void;
    onEnsureExpanded: (dir: string) => Promise<void>;
    onCreate: (path: string, folder: boolean) => Promise<void>;
    onRename: (path: string, target: string) => Promise<void>;
    onDelete: (path: string) => Promise<void>;
  } = $props();

  type Row = { entry: Entry; depth: number };

  let creating = $state<{ dir: string; folder: boolean; name: string } | null>(null);
  let renaming = $state<{ path: string; name: string } | null>(null);
  let deleting = $state<string | null>(null);

  const rows = $derived.by(() => {
    const out: Row[] = [];
    const walk = (dir: string, depth: number) => {
      for (const entry of children[dir] ?? []) {
        out.push({ entry, depth });
        if (entry.dir && expanded[entry.path]) walk(entry.path, depth + 1);
      }
    };
    walk("", 0);
    return out;
  });

  function targetDir(): string {
    if (!selectedPath) return "";
    const entry = rows.find((r) => r.entry.path === selectedPath)?.entry;
    return entry?.dir ? entry.path : parentDir(selectedPath);
  }

  /** Öffnet das Inline-Eingabefeld für eine neue Datei oder einen neuen Ordner. */
  export async function startCreate(folder: boolean) {
    const dir = targetDir();
    if (dir && !expanded[dir]) await onEnsureExpanded(dir);
    creating = { dir, folder, name: "" };
  }

  async function finishCreate() {
    if (!creating) return;
    const { dir, folder, name } = creating;
    creating = null;
    const clean = name.trim().replace(/^\/+/, "");
    if (!clean) return;
    await onCreate(dir ? `${dir}/${clean}` : clean, folder);
  }

  async function finishRename() {
    if (!renaming) return;
    const { path, name } = renaming;
    renaming = null;
    const clean = name.trim();
    if (!clean || clean === fileName(path)) return;
    const parent = parentDir(path);
    await onRename(path, parent ? `${parent}/${clean}` : clean);
  }

  async function confirmDelete() {
    const path = deleting;
    deleting = null;
    if (!path) return;
    await onDelete(path);
  }

  function inputKeys(event: KeyboardEvent, done: () => void, cancel: () => void) {
    if (event.key === "Enter") done();
    if (event.key === "Escape") cancel();
  }

  // Fokus sofort setzen und den Dateinamen ohne Endung markieren.
  const focusInput: Attachment<HTMLInputElement> = (node) => {
    node.focus();
    const dot = node.value.lastIndexOf(".");
    node.setSelectionRange(0, dot > 0 ? dot : node.value.length);
  };
</script>

{#snippet createRow(depth: number)}
  {#if creating}
    <li class="row" style="--depth: {depth}">
      <span class="icon">{creating.folder ? "▸" : ""}</span>
      <input
        class="inline"
        placeholder={creating.folder ? t("files.namePlaceholderFolder") : t("files.namePlaceholderFile")}
        bind:value={creating.name}
        {@attach focusInput}
        onkeydown={(e) => inputKeys(e, finishCreate, () => (creating = null))}
        onblur={finishCreate}
        aria-label="Name"
      />
    </li>
  {/if}
{/snippet}

<ul class="tree" role="tree" aria-label={t("files.tree")}>
  {#if creating && creating.dir === ""}
    {@render createRow(0)}
  {/if}
  {#each rows as { entry, depth } (entry.path)}
    <li
      class={[
        "row",
        {
          selected: selectedPath === entry.path,
          ignored: entry.ignored,
          "open-file": activePath === entry.path,
        },
      ]}
      style="--depth: {depth}"
      data-git={gitState[entry.path] ?? null}
      role="treeitem"
      aria-selected={selectedPath === entry.path}
      aria-expanded={entry.dir ? !!expanded[entry.path] : undefined}
    >
      {#if renaming?.path === entry.path}
        <span class="icon">{entry.dir ? "▸" : ""}</span>
        <input
          class="inline"
          bind:value={renaming.name}
          {@attach focusInput}
          onkeydown={(e) => inputKeys(e, finishRename, () => (renaming = null))}
          onblur={finishRename}
          aria-label={t("files.newName")}
        />
      {:else if deleting === entry.path}
        <span class="confirm">{t(entry.dir ? "files.deleteConfirmDir" : "files.deleteConfirm", { name: entry.name })}</span>
        <button class="mini danger" onclick={confirmDelete}>{t("files.delete")}</button>
        <button class="mini" onclick={() => (deleting = null)}>{t("files.no")}</button>
      {:else}
        <button class="entry" onclick={() => onToggle(entry)} title={entry.path}>
          <span class="icon">{entry.dir ? (expanded[entry.path] ? "▾" : "▸") : ""}</span>
          <span class="label">{entry.name}</span>
          {#if isDirty(entry.path)}<span class="dot" title={t("files.unsaved")}></span>{/if}
        </button>
        <span class="actions">
          <button class="mini" title={t("files.rename")} aria-label={t("files.renameItem", { name: entry.name })} onclick={() => (renaming = { path: entry.path, name: entry.name })}>✎</button>
          <button class="mini" title={t("files.delete")} aria-label={t("files.deleteItem", { name: entry.name })} onclick={() => (deleting = entry.path)}>🗑</button>
        </span>
      {/if}
    </li>
    {#if creating && entry.dir && creating.dir === entry.path && expanded[entry.path]}
      {@render createRow(depth + 1)}
    {/if}
  {:else}
    {#if children[""]}<li class="muted empty-tree">{t("files.emptyFolder")}</li>{/if}
  {/each}
</ul>

<style>
  .tree { list-style: none; margin: 0; padding: 6px; overflow: auto; flex: 1; min-height: 0; }
  .row { position: relative; display: flex; align-items: center; gap: 4px; padding-left: calc(var(--depth) * 14px); border-radius: 6px; min-height: 26px; }
  .row:hover, .row.selected { background: var(--surface-hover); }
  .row.open-file .label { font-weight: 600; }
  .row.ignored .label { color: var(--text-subtle); }
  .row[data-git="modified"] .label, .row[data-git="renamed"] .label, .row[data-git="type-change"] .label { color: var(--warn-fg); }
  .row[data-git="added"] .label, .row[data-git="untracked"] .label { color: var(--ok-fg); }
  .entry { all: unset; cursor: pointer; display: flex; align-items: center; gap: 4px; flex: 1; min-width: 0; padding: 3px 4px; }
  .icon { width: 12px; font-size: 10px; color: var(--text-subtle); flex: none; text-align: center; }
  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--accent); flex: none; }
  .actions { display: none; gap: 2px; padding-right: 4px; }
  .row:hover .actions, .row:focus-within .actions { display: flex; }
  .mini { all: unset; cursor: pointer; font-size: 12px; padding: 2px 7px; border-radius: 6px; border: 1px solid var(--border); background: var(--surface); white-space: nowrap; }
  .actions .mini { border: 0; background: transparent; color: var(--text-muted); padding: 2px 5px; }
  .actions .mini:hover { background: var(--surface-hover); }
  .mini.danger { background: var(--err-fg); color: var(--surface); border-color: var(--err-fg); }
  .inline { flex: 1; min-width: 0; padding: 3px 6px !important; font-size: 13px; }
  .confirm { flex: 1; font-size: 12.5px; padding: 3px 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .empty-tree { padding: 12px; font-size: 13px; }
</style>
