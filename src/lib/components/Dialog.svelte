<script lang="ts">
  import type { Snippet } from "svelte";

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

  const FOCUSABLE =
    'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

  $effect(() => {
    if (!open || !panel) return;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const first = panel.querySelector<HTMLElement>(FOCUSABLE);
    (first ?? panel).focus();

    const onKeyDown = (event: KeyboardEvent) => {
      // Tasten gehören dem obersten Dialog.
      if (panel?.querySelector('[role="dialog"]')) return;
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
        return;
      }
      if (event.key !== "Tab" || !panel) return;
      const items = [...panel.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.offsetParent !== null);
      if (items.length === 0) {
        event.preventDefault();
        panel.focus();
        return;
      }
      const head = items[0];
      const tail = items[items.length - 1];
      if (event.shiftKey && (document.activeElement === head || !panel.contains(document.activeElement))) {
        event.preventDefault();
        tail.focus();
      } else if (!event.shiftKey && document.activeElement === tail) {
        event.preventDefault();
        head.focus();
      }
    };

    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      previous?.focus?.();
    };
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
