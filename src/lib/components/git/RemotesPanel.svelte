<script lang="ts">
  import { sync, type Remote } from "$lib/git";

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
      return `Remote ${name} gespeichert.`;
    });
  }

  function remove(name: string) {
    run(async () => {
      await sync.removeRemote(repo, name);
      confirmRemove = null;
      return `Remote ${name} entfernt. Die Daten auf dem Server bleiben unberührt.`;
    });
  }

  function add() {
    const name = newName.trim();
    run(async () => {
      await sync.addRemote(repo, name, newUrl.trim());
      newName = "";
      newUrl = "";
      return `Remote ${name} hinzugefügt.`;
    });
  }
</script>

<section class="card" style="padding: 0; overflow: hidden">
  <ul class="remotes">
    {#each remotes as remote (remote.name)}
      <li>
        {#if editing === remote.name}
          <input class="name-in" type="text" bind:value={editName} aria-label="Name" />
          <input class="url-in" type="text" bind:value={editUrl} aria-label="Adresse" />
          <button class="secondary" onclick={() => (editing = null)} disabled={busy}>Abbrechen</button>
          <button class="primary" onclick={() => saveEdit(remote)} disabled={busy || !editName.trim() || !editUrl.trim()}>Speichern</button>
        {:else}
          <span class="name">{remote.name}</span>
          <span class="url" title={remote.url}>{remote.url}</span>
          {#if confirmRemove === remote.name}
            <span class="warn">Wirklich entfernen?</span>
            <button class="secondary" onclick={() => (confirmRemove = null)} disabled={busy}>Nein</button>
            <button class="danger" onclick={() => remove(remote.name)} disabled={busy}>Entfernen</button>
          {:else}
            <button class="secondary" onclick={() => startEdit(remote)} disabled={busy}>Bearbeiten</button>
            <button class="secondary" onclick={() => (confirmRemove = remote.name)} disabled={busy}>Entfernen</button>
          {/if}
        {/if}
      </li>
    {:else}
      <li class="muted">Noch kein Remote. Trage die Adresse deines Git-Dienstes ein, z. B. von GitHub, GitLab oder deiner eigenen Gitea.</li>
    {/each}
    <li class="add">
      <input class="name-in" type="text" placeholder={remotes.length ? "name" : "origin"} bind:value={newName} aria-label="Name des neuen Remotes" />
      <input class="url-in" type="text" placeholder="https://… oder git@…" bind:value={newUrl} aria-label="Adresse des neuen Remotes" />
      <button class="secondary" onclick={add} disabled={busy || !newName.trim() || !newUrl.trim()}>Hinzufügen</button>
    </li>
  </ul>
</section>

<style>
  .remotes { list-style: none; margin: 0; padding: 0; }
  .remotes li { display: flex; align-items: center; gap: 10px; padding: 10px 14px; border-bottom: 1px solid #f4f4f5; }
  .remotes li:last-child { border-bottom: 0; }
  .name { font-weight: 600; min-width: 90px; }
  .url { flex: 1; color: #52525b; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name-in { width: 110px; }
  .url-in { flex: 1; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .add { background: #fafafa; }
  .warn { color: #b91c1c; font-size: 13px; }
  .danger { border: 0; background: #dc2626; color: #fff; border-radius: 8px; padding: 7px 14px; cursor: pointer; }
  .muted { color: #71717a; }
  @media (prefers-color-scheme: dark) {
    .remotes li { border-color: #27272a; }
    .add { background: #111113; }
    .url { color: #a1a1aa; }
  }
</style>
