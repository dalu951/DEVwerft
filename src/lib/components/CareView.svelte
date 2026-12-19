<script lang="ts">
  import BranchCare from "./care/BranchCare.svelte";
  import DepsCare from "./care/DepsCare.svelte";
  import ReleaseCare from "./care/ReleaseCare.svelte";
  import ReviewCare from "./care/ReviewCare.svelte";
  import SecurityCare from "./care/SecurityCare.svelte";
  import TriageCare from "./care/TriageCare.svelte";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016).
  let { repo }: { repo: string } = $props();

  const tabs = ["Branches", "Abhängigkeiten", "Sicherheit", "Releases", "Issues & PRs", "Reviews"] as const;
  let tab = $state<(typeof tabs)[number]>("Branches");
</script>

<header>
  <h1>Repo-Pflege</h1>
</header>

{#if repo}
  <p class="muted care-path">Alte Branches, Abhängigkeiten, Sicherheit, Releases und Reviews eingehender Pull Requests. Alles läuft auf deinem Rechner.</p>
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
    {:else if tab === "Reviews"}
      <ReviewCare {repo} />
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
