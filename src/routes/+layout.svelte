<script lang="ts">
  import "../app.css";
  import "#lib/ui.css";
  import { theme } from "#lib/theme.svelte";
  let { children } = $props();
  theme.init();
</script>

{@render children()}
