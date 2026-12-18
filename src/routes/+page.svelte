<script lang="ts">
  import CareView from "$lib/components/CareView.svelte";
  import CompanionView from "$lib/components/CompanionView.svelte";
  import ForgeView from "$lib/components/ForgeView.svelte";
  import GitView from "$lib/components/GitView.svelte";
  import NewProject from "$lib/components/NewProject.svelte";
  import ModelsView from "$lib/components/ModelsView.svelte";
  import RoadmapView from "$lib/components/RoadmapView.svelte";
  import Sessions from "$lib/Sessions.svelte";
  import Setup from "$lib/Setup.svelte";
  import SkillBrowser from "$lib/SkillBrowser.svelte";

  const sections = ["Neues Projekt", "Sitzungen", "Roadmap", "Skills", "Git", "Dienste", "Repo-Pflege", "Modelle", "Handy", "Einrichtung"] as const;
  let active = $state<(typeof sections)[number]>("Sitzungen");

  // Neue Projekte öffnen die vorhandene Sitzungsansicht mit dem Projektordner.
  function startSession(path: string) {
    localStorage.setItem("devwerft.workdir", path);
    active = "Sitzungen";
  }
</script>

<div class="shell">
  <nav aria-label="Hauptbereiche">
    <div class="brand"><img src="/favicon.svg" alt="" width="22" height="22" />DEVwerft</div>
    {#each sections as section}
      <button class:active={active === section} onclick={() => (active = section)}>{section}</button>
    {/each}
  </nav>

  <main>
    {#if active === "Neues Projekt"}
      <NewProject onStartSession={startSession} />
    {:else if active === "Sitzungen"}
      <Sessions />
    {:else if active === "Einrichtung"}
      <Setup />
    {:else if active === "Git"}
      <GitView />
    {:else if active === "Skills"}
      <SkillBrowser />
    {:else if active === "Dienste"}
      <ForgeView />
    {:else if active === "Repo-Pflege"}
      <CareView />
    {:else if active === "Roadmap"}
      <RoadmapView />
    {:else if active === "Modelle"}
      <ModelsView />
    {:else if active === "Handy"}
      <CompanionView />
    {:else}
      <h1>{active}</h1>
      <p class="muted">Dieser Bereich folgt in den nächsten Schritten.</p>
    {/if}
  </main>
</div>
