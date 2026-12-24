<script lang="ts">
  import { navigation, pieces } from "#lib/sections";

  // Ein Text, in dem der Name eines Bereichs dorthin führt. In der einfachen Ansicht stünde
  // man sonst vor einem Namen, den die Seitenleiste nicht zeigt.
  let { text }: { text: string } = $props();
</script>

{#each pieces(text) as { text: part, area }, i (i)}{#if area && navigation.reaches(area)}<button type="button" onclick={() => navigation.go(area)}>{part}</button>{:else}{part}{/if}{/each}

<style>
  button { font: inherit; color: inherit; background: none; border: 0; padding: 0; text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
</style>
