<script lang="ts">
  import EccView from "$lib/components/EccView.svelte";
  import ForgeView from "$lib/components/ForgeView.svelte";
  import GitView from "$lib/components/GitView.svelte";
  import SkillBrowser from "$lib/SkillBrowser.svelte";

  const sections = ["Sitzungen", "Skills", "Git", "Dienste", "Repo-Pflege", "ECC"] as const;
  let active = $state<(typeof sections)[number]>("Git");
</script>

<div class="shell">
  <nav aria-label="Hauptbereiche">
    <div class="brand">Devwerft</div>
    {#each sections as section}
      <button class:active={active === section} onclick={() => (active = section)}>{section}</button>
    {/each}
  </nav>

  <main>
    {#if active === "ECC"}
      <EccView />
    {:else if active === "Git"}
      <GitView />
    {:else if active === "Skills"}
      <SkillBrowser />
    {:else if active === "Dienste"}
      <ForgeView />
    {:else}
      <h1>{active}</h1>
      <p class="muted">Dieser Bereich folgt in den nächsten Schritten.</p>
    {/if}
  </main>
</div>
