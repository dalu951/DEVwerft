<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { git } from "$lib/git";
  import BranchCare from "./care/BranchCare.svelte";
  import DepsCare from "./care/DepsCare.svelte";
  import ReleaseCare from "./care/ReleaseCare.svelte";
  import SecurityCare from "./care/SecurityCare.svelte";
  import TriageCare from "./care/TriageCare.svelte";

  // Gleicher Schlüssel wie die Git-Ansicht: beide arbeiten am selben Repository.
  const STORAGE_KEY = "devwerft.lastRepo";

  const tabs = ["Branches", "Abhängigkeiten", "Sicherheit", "Releases", "Issues & PRs"] as const;
  let tab = $state<(typeof tabs)[number]>("Branches");
  let repo = $state<string | null>(localStorage.getItem(STORAGE_KEY));
  let error = $state<string | null>(null);

  async function chooseRepo() {
    const picked = await open({ directory: true, multiple: false, title: "Repository öffnen" });
    if (typeof picked !== "string") return;
    try {
      const info = await git.open(picked);
      repo = info.root;
      localStorage.setItem(STORAGE_KEY, info.root);
      error = null;
    } catch (err) {
      error = String(err);
    }
  }
</script>

<header>
  <h1>Repo-Pflege</h1>
  <button class="secondary" onclick={chooseRepo}>Repository öffnen …</button>
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}

{#if !repo}
  <section class="card empty">
    <p><strong>Noch kein Repository geöffnet</strong></p>
    <p class="muted">Devwerft hält dein Repository sauber: alte Branches, Abhängigkeiten, Sicherheit und Releases. Alles läuft auf deinem Rechner.</p>
    <button class="primary" onclick={chooseRepo}>Repository öffnen …</button>
  </section>
{:else}
  <p class="muted care-path" title={repo}>{repo}</p>
  <div class="tabs" role="tablist">
    {#each tabs as name}
      <button role="tab" aria-selected={tab === name} class:active={tab === name} onclick={() => (tab = name)}>{name}</button>
    {/each}
  </div>
  {#key repo}
    {#if tab === "Branches"}
      <BranchCare {repo} />
    {:else if tab === "Abhängigkeiten"}
      <DepsCare {repo} />
    {:else if tab === "Sicherheit"}
      <SecurityCare {repo} />
    {:else if tab === "Releases"}
      <ReleaseCare {repo} />
    {:else if tab === "Issues & PRs"}
      <TriageCare {repo} />
    {/if}
  {/key}
{/if}

<style>
  .care-path { margin: -8px 0 16px; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tabs { display: flex; gap: 4px; border-bottom: 1px solid #e4e4e7; margin-bottom: 20px; }
  .tabs button { all: unset; padding: 8px 12px; cursor: pointer; color: #71717a; border-bottom: 2px solid transparent; margin-bottom: -1px; }
  .tabs button.active { color: inherit; font-weight: 500; border-bottom-color: currentColor; }
  .tabs button:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  @media (prefers-color-scheme: dark) { .tabs { border-color: #27272a; } }
</style>
