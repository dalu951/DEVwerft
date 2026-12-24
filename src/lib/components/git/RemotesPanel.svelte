<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { sync, type Remote } from "#lib/git";

  // Remotes eines Repositorys: anlegen, Adresse ändern, umbenennen, entfernen.
  let {
    repo,
    remotes,
    busy,
    run,
  }: {
    repo: string;
    remotes: Remote[];
    busy: boolean;
    run: (action: () => Promise<string | void>) => void;
  } = $props();

  let editing = $state<string | null>(null);
  let editName = $state("");
  let editUrl = $state("");
  let confirmRemove = $state<string | null>(null);
  let newName = $state("");
  let newUrl = $state("");

  function startEdit(remote: Remote) {
    editing = remote.name;
    editName = remote.name;
    editUrl = remote.url;
    confirmRemove = null;
  }

  function saveEdit(remote: Remote) {
    const name = editName.trim();
    const url = editUrl.trim();
    run(async () => {
      if (url !== remote.url) await sync.setRemoteUrl(repo, remote.name, url);
      if (name !== remote.name) await sync.renameRemote(repo, remote.name, name);
      editing = null;
      return t("remotes.saved", { name });
    });
  }

  function remove(name: string) {
    run(async () => {
      await sync.removeRemote(repo, name);
      confirmRemove = null;
      return t("remotes.removed", { name });
    });
  }

  function add() {
    const name = newName.trim();
    run(async () => {
      await sync.addRemote(repo, name, newUrl.trim());
      newName = "";
      newUrl = "";
      return t("remotes.added", { name });
    });
  }
</script>

<section class="card" style="padding: 0; overflow: hidden">
  <ul class="remotes">
    {#each remotes as remote (remote.name)}
      <li>
        {#if editing === remote.name}
          <input class="name-in" type="text" bind:value={editName} aria-label={t("remotes.name")} />
          <input class="url-in" type="text" bind:value={editUrl} aria-label={t("remotes.url")} />
          <button class="secondary" onclick={() => (editing = null)} disabled={busy}>{t("remotes.cancel")}</button>
          <button class="primary" onclick={() => saveEdit(remote)} disabled={busy || !editName.trim() || !editUrl.trim()}>{t("remotes.save")}</button>
        {:else}
          <span class="name">{remote.name}</span>
          <span class="url" title={remote.url}>{remote.url}</span>
          {#if confirmRemove === remote.name}
            <span class="warn">{t("remotes.confirm")}</span>
            <button class="secondary" onclick={() => (confirmRemove = null)} disabled={busy}>{t("remotes.no")}</button>
            <button class="danger" onclick={() => remove(remote.name)} disabled={busy}>{t("remotes.remove")}</button>
          {:else}
            <button class="secondary" onclick={() => startEdit(remote)} disabled={busy}>{t("remotes.edit")}</button>
            <button class="secondary" onclick={() => (confirmRemove = remote.name)} disabled={busy}>{t("remotes.remove")}</button>
          {/if}
        {/if}
      </li>
    {:else}
      <li class="muted">{t("remotes.empty")}</li>
    {/each}
    <li class="add">
      <input class="name-in" type="text" placeholder={remotes.length ? "name" : "origin"} bind:value={newName} aria-label={t("remotes.newName")} />
      <input class="url-in" type="text" placeholder={t("remotes.urlPlaceholder")} bind:value={newUrl} aria-label={t("remotes.newUrl")} />
      <button class="secondary" onclick={add} disabled={busy || !newName.trim() || !newUrl.trim()}>{t("remotes.add")}</button>
    </li>
  </ul>
</section>

<style>
  .remotes { list-style: none; margin: 0; padding: 0; }
  .remotes li { display: flex; align-items: center; gap: 10px; padding: 10px 14px; border-bottom: 1px solid #f4f4f5; }
  .remotes li:last-child { border-bottom: 0; }
  .name { font-weight: 600; min-width: 90px; }
  .url { flex: 1; color: var(--text-soft); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name-in { width: 110px; }
  .url-in { flex: 1; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .add { background: #fafafa; }
  .warn { color: var(--err-fg); font-size: 13px; }
  .danger { border: 0; background: #dc2626; color: #fff; border-radius: 8px; padding: 7px 14px; cursor: pointer; }
  .muted { color: var(--text-muted); }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .remotes li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .add { background: #111113; }
    :global(:root:not([data-theme="light"])) .url { color: var(--text-muted); }
  }
  :global(:root[data-theme="dark"]) .remotes li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .add { background: #111113; }
  :global(:root[data-theme="dark"]) .url { color: var(--text-muted); }
</style>
