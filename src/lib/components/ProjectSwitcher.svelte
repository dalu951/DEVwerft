<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { belongsTo, workspace, type RunningAgent } from "#lib/projects.svelte";
  import { t } from "#lib/i18n/index.svelte";

  let {
    agents = [],
    onNewProject,
    onShowAll,
  }: { agents?: RunningAgent[]; onNewProject: () => void; onShowAll?: () => void } = $props();

  let openList = $state(false);
  let confirmRemove = $state<string | null>(null);
  let error = $state<string | null>(null);
  let root = $state<HTMLElement | null>(null);

  const busyIn = (path: string) => agents.filter((a) => belongsTo(path, a.workdir)).length;

  async function act(work: () => Promise<unknown>) {
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    }
  }

  function choose(id: string) {
    openList = false;
    confirmRemove = null;
    act(() => workspace.activate(id));
  }

  function addFolder() {
    openList = false;
    act(() => workspace.addFromDialog());
  }

  function newProject() {
    openList = false;
    onNewProject();
  }

  function showAll() {
    openList = false;
    onShowAll?.();
  }

  function onWindowClick(event: MouseEvent) {
    if (openList && root && !root.contains(event.target as Node)) {
      openList = false;
      confirmRemove = null;
    }
  }

  function onKey(event: KeyboardEvent) {
    if (event.key === "Escape" && openList) {
      openList = false;
      confirmRemove = null;
    }
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onKey} />

<div class="switcher" bind:this={root}>
  <button
    class="current"
    aria-haspopup="listbox"
    aria-expanded={openList}
    onclick={() => (openList = !openList)}
    title={workspace.active?.path ?? t("switcher.none")}
  >
    <span class="avatar" aria-hidden="true">{(workspace.active?.name ?? "+").slice(0, 1).toUpperCase()}</span>
    <span class="label">
      <span class="caption">{t("switcher.caption")}</span>
      <span class="name">{workspace.active?.name ?? t("switcher.choose")}</span>
    </span>
    <span class="chevron" aria-hidden="true">▾</span>
  </button>

  {#if openList}
    <div class="popover" role="listbox" aria-label={t("switcher.list")}>
      {#each workspace.projects as project (project.id)}
        {const busy = $derived(busyIn(project.path))}
        <div class={["item", { selected: project.id === workspace.activeId }]}>
          {#if confirmRemove === project.id}
            <div class="confirm">
              <span>{t("switcher.confirmRemove")}</span>
              <div class="confirm-actions">
                <button class="link" onclick={() => (confirmRemove = null)}>{t("common.cancel")}</button>
                <button class="link danger" onclick={() => { confirmRemove = null; act(() => workspace.remove(project.id)); }}>{t("common.remove")}</button>
              </div>
            </div>
          {:else}
            <button
              class="pick"
              role="option"
              aria-selected={project.id === workspace.activeId}
              onclick={() => choose(project.id)}
              title={project.path}
            >
              <span class="avatar small" aria-hidden="true">{project.name.slice(0, 1).toUpperCase()}</span>
              <span class="text">
                <span class="name">
                  {project.name}
                  {#if project.kind === "game"}<span class="tag">{t("common.game")}</span>{/if}
                  {#if project.missing}<span class="tag warn">{t("switcher.missing")}</span>{/if}
                </span>
                <span class="path">{project.path}</span>
              </span>
              {#if busy}<span class="dot" title={t("switcher.busy", { count: busy })}></span>{/if}
            </button>
            <button class="remove" title={t("switcher.removeTitle")} aria-label={t("switcher.removeLabel", { name: project.name })} onclick={() => (confirmRemove = project.id)}>×</button>
          {/if}
        </div>
      {:else}
        <p class="empty-list">{t("switcher.empty")}</p>
      {/each}
      <div class="actions">
        {#if onShowAll}
          <button class="action" onclick={showAll}>{t("switcher.showAll")}</button>
        {/if}
        <button class="action" onclick={addFolder}>{t("switcher.addFolder")}</button>
        <button class="action" onclick={newProject}>{t("switcher.newProject")}</button>
      </div>
    </div>
  {/if}
  {#if error}<p class="error" role="alert"><Pointed text={error} /></p>{/if}
</div>

<style>
  .switcher { position: relative; margin: 0 0 14px; }
  .current { all: unset; box-sizing: border-box; width: 100%; display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 10px; background: #fff; box-shadow: 0 0 0 1px #e4e4e7; cursor: pointer; }
  .current:hover { box-shadow: 0 0 0 1px #d4d4d8; }
  .current:focus-visible, .pick:focus-visible, .action:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .avatar { width: 28px; height: 28px; flex: none; border-radius: 8px; display: grid; place-items: center; background: #18181b; color: #fff; font-weight: 600; font-size: 13px; }
  .avatar.small { width: 24px; height: 24px; font-size: 12px; border-radius: 7px; background: #3f3f46; }
  .label { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .caption { font-size: 11px; color: var(--text-muted); }
  .name { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chevron { color: var(--text-muted); font-size: 12px; }
  .popover { position: absolute; z-index: 20; top: calc(100% + 6px); left: 0; width: 320px; max-height: 420px; overflow: auto; background: #fff; border-radius: 12px; box-shadow: 0 0 0 1px #e4e4e7, 0 12px 32px rgba(0, 0, 0, 0.12); padding: 6px; }
  .item { display: flex; align-items: center; border-radius: 8px; }
  .item:hover, .item.selected { background: #f4f4f5; }
  .pick { all: unset; flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; padding: 7px 8px; cursor: pointer; border-radius: 8px; }
  .text { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .path { font-size: 11px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag { font-size: 10.5px; font-weight: 500; padding: 1px 6px; border-radius: 999px; background: #e4e4e7; margin-left: 4px; }
  .tag.warn { background: var(--warn-bg); color: var(--warn-fg); }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: #16a34a; box-shadow: 0 0 0 3px #dcfce7; flex: none; }
  .remove { all: unset; width: 24px; height: 24px; display: grid; place-items: center; margin-right: 4px; border-radius: 6px; color: var(--text-subtle); cursor: pointer; opacity: 0; }
  .item:hover .remove, .item:focus-within .remove { opacity: 1; }
  .remove:hover { background: #e4e4e7; color: #18181b; }
  .confirm { padding: 8px; font-size: 12.5px; display: flex; flex-direction: column; gap: 6px; width: 100%; }
  .confirm-actions { display: flex; justify-content: flex-end; gap: 12px; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-weight: 500; }
  .link.danger { color: var(--err-fg); }
  .actions { border-top: 1px solid #f4f4f5; margin-top: 6px; padding-top: 6px; display: flex; flex-direction: column; }
  .action { all: unset; padding: 8px; border-radius: 8px; cursor: pointer; font-size: 13px; }
  .action:hover { background: #f4f4f5; }
  .empty-list { margin: 8px; color: var(--text-muted); font-size: 13px; }
  .error { color: var(--err-fg); font-size: 12px; margin: 6px 2px 0; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .current, :global(:root:not([data-theme="light"])) .popover { background: #09090b; box-shadow: 0 0 0 1px #27272a; }
    :global(:root:not([data-theme="light"])) .popover { box-shadow: 0 0 0 1px #27272a, 0 12px 32px rgba(0, 0, 0, 0.5); }
    :global(:root:not([data-theme="light"])) .avatar { background: #fafafa; color: #09090b; }
    :global(:root:not([data-theme="light"])) .avatar.small { background: #3f3f46; color: #fafafa; }
    :global(:root:not([data-theme="light"])) .item:hover, :global(:root:not([data-theme="light"])) .item.selected, :global(:root:not([data-theme="light"])) .action:hover { background: #18181b; }
    :global(:root:not([data-theme="light"])) .tag { background: #27272a; }
    :global(:root:not([data-theme="light"])) .remove:hover { background: #27272a; color: #fafafa; }
    :global(:root:not([data-theme="light"])) .actions { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .current, :global(:root[data-theme="dark"]) .popover { background: #09090b; box-shadow: 0 0 0 1px #27272a; }
  :global(:root[data-theme="dark"]) .popover { box-shadow: 0 0 0 1px #27272a, 0 12px 32px rgba(0, 0, 0, 0.5); }
  :global(:root[data-theme="dark"]) .avatar { background: #fafafa; color: #09090b; }
  :global(:root[data-theme="dark"]) .avatar.small { background: #3f3f46; color: #fafafa; }
  :global(:root[data-theme="dark"]) .item:hover, :global(:root[data-theme="dark"]) .item.selected, :global(:root[data-theme="dark"]) .action:hover { background: #18181b; }
  :global(:root[data-theme="dark"]) .tag { background: #27272a; }
  :global(:root[data-theme="dark"]) .remove:hover { background: #27272a; color: #fafafa; }
  :global(:root[data-theme="dark"]) .actions { border-color: #27272a; }
</style>
