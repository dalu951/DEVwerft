<script lang="ts">
  import type { Snippet } from "svelte";
  import { trapFocus } from "#lib/focusTrap";

  // Barrierefreier Dialog mit Fokus-Falle, Rückgabe des vorherigen Fokus,
  // Escape-Abbruch und Backdrop-Klick.
  let {
    open,
    label,
    onClose,
    wide = false,
    full = false,
    children,
  }: {
    open: boolean;
    label: string;
    onClose: () => void;
    wide?: boolean;
    /** Füllt das ganze Fenster, für einen eigenen Arbeitsbereich. */
    full?: boolean;
    children: Snippet;
  } = $props();

  let panel = $state<HTMLElement | null>(null);

  $effect(() => {
    if (open && panel) return trapFocus(panel, () => onClose());
  });
</script>

{#if open}
  <div class="dialog-backdrop" role="presentation" onclick={onClose}></div>
  <div
    class="dialog-panel card"
    class:wide
    class:full
    role="dialog"
    aria-modal="true"
    aria-label={label}
    tabindex="-1"
    bind:this={panel}
  >
    {@render children()}
  </div>
{/if}

<style>
  .dialog-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(9, 9, 11, 0.45);
    z-index: 120;
  }
  .dialog-panel {
    position: fixed;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    z-index: 121;
    width: min(460px, calc(100vw - 32px));
    max-height: calc(100vh - 48px);
    overflow: auto;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.25);
  }
  .dialog-panel.wide {
    width: min(720px, calc(100vw - 32px));
  }
  /* Ohne `transform`, sonst richten sich Dialoge darin nicht am Fenster aus. */
  .dialog-panel.full {
    inset: 0;
    transform: none;
    width: auto;
    max-height: none;
    padding: 0;
    border: 0;
    border-radius: 0;
    overflow: hidden;
  }
</style>
