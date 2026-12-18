<script lang="ts">
  import CareView from "$lib/components/CareView.svelte";
  import ForgeView from "$lib/components/ForgeView.svelte";
  import GitView from "$lib/components/GitView.svelte";
  import ModelsView from "$lib/components/ModelsView.svelte";
  import Sessions from "$lib/Sessions.svelte";
  import Setup from "$lib/Setup.svelte";
  import SkillBrowser from "$lib/SkillBrowser.svelte";

  const sections = ["Sitzungen", "Skills", "Git", "Dienste", "Repo-Pflege", "Modelle", "Einrichtung"] as const;
  let active = $state<(typeof sections)[number]>("Sitzungen");
</script>

<div class="shell">
  <nav aria-label="Hauptbereiche">
    <div class="brand"><img src="/favicon.svg" alt="" width="22" height="22" />DEVwerft</div>
    {#each sections as section}
      <button class:active={active === section} onclick={() => (active = section)}>{section}</button>
    {/each}
  </nav>

  <main>
    {#if active === "Sitzungen"}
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
    {:else if active === "Modelle"}
      <ModelsView />
    {:else}
      <h1>{active}</h1>
      <p class="muted">Dieser Bereich folgt in den nächsten Schritten.</p>
    {/if}
  </main>
</div>
