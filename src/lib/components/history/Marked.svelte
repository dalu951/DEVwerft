<script lang="ts">
  import { marks } from "#lib/archive";

  // Text mit hervorgehobenen Suchwörtern, immer als Text, nie als HTML.
  let { text, words }: { text: string; words: string[] } = $props();
</script>

{#each marks(text, words) as part, i (i)}{#if part.hit}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}

<style>
  mark { background: var(--warn-bg); color: var(--warn-fg); border-radius: 3px; padding: 0 1px; }
</style>
