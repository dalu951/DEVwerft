<script lang="ts">
  import "../app.css";
  import "#lib/ui.css";
  import { theme } from "#lib/theme.svelte";
  let { children } = $props();
  theme.init();

  // WebKit blättert je nach Schrift nicht oder nur halb zu einem Textfeld unter dem Fensterrand
  // und springt beim nächsten Bildaufbau sogar zurück. Deshalb danach noch einmal.
  function reveal(event: FocusEvent) {
    const field = event.target;
    if (!(field instanceof HTMLElement) || !field.matches("input, textarea, select")) return;
    const show = () => {
      if (document.activeElement === field) field.scrollIntoView({ block: "nearest" });
    };
    show();
    requestAnimationFrame(() => requestAnimationFrame(show));
  }
</script>

<svelte:window onfocusin={reveal} />

{@render children()}
