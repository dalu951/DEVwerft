<script lang="ts">
  // Ein QR-Code mit den Schritten daneben. Der Grund bleibt weiß, sonst lesen
  // manche Kameras den Code im dunklen Aussehen nicht.
  import type { Snippet } from "svelte";

  let { svg, label, children }: { svg: string; label: string; children: Snippet } = $props();

  const svgStart = /^\s*(?:<\?xml[^?<>]*\?>\s*)?<svg[\s>]/i;
  const svgEnd = /<\/svg>\s*$/i;
  const unsafeSvg = /<script\b|<foreignObject\b|\bon[a-z]+\s*=|javascript:/i;

  // Die Rust-Crate `qrcode` liefert reines SVG (mit `<?xml ...?>`-Kopf).
  // Andere oder potenziell aktive Inhalte werden hier defensiv abgewiesen.
  const safeSvg = $derived(
    svgStart.test(svg) && svgEnd.test(svg) && !unsafeSvg.test(svg) ? svg : "",
  );
</script>

<div class="scan">
  <!-- Bewusstes {@html}: rendert ausschließlich das oben geprüfte QR-SVG. -->
  <div class="qr" role="img" aria-label={label}>{@html safeSvg}</div>
  <div class="text">{@render children()}</div>
</div>

<style>
  .scan { display: flex; gap: 20px; align-items: flex-start; }
  .qr { flex: 0 0 200px; background: #fff; border-radius: 12px; padding: 8px; line-height: 0; box-sizing: border-box; }
  .qr :global(svg) { width: 100%; height: auto; }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 10px; line-height: 1.55; }
  .text :global(p) { margin: 0; }
  .text :global(ol), .text :global(ul) { margin: 0; padding-left: 20px; }
  @media (max-width: 620px) { .scan { flex-direction: column; } }
</style>
