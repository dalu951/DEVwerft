<script lang="ts">
  import { EditorView } from "@codemirror/view";
  import type { EditorState } from "@codemirror/state";
  import { onDestroy } from "svelte";
  import type { EditorPrefs } from "$lib/files";
  import { reconfigurePrefs, revealLine } from "./codemirror";

  // Zeigt einen Editorzustand an. Beim Tabwechsel wird nur der Zustand getauscht,
  // so bleiben Auswahl und Rückgängig-Verlauf jedes Tabs erhalten.
  let { state, prefs }: { state: EditorState; prefs?: EditorPrefs } = $props();

  let host: HTMLDivElement;
  let view: EditorView | null = null;

  $effect(() => {
    if (!view) {
      view = new EditorView({ state, parent: host });
    } else if (view.state !== state) {
      view.setState(state);
    }
  });

  $effect(() => {
    if (view && prefs) reconfigurePrefs(view, prefs);
  });

  onDestroy(() => view?.destroy());

  export function reveal(line: number, column = 1, length = 0) {
    if (view) revealLine(view, line, column, length);
  }

  export function focus() {
    view?.focus();
  }

  /** Aktueller Zustand der Ansicht (kann neuer sein als die Prop). */
  export function current(): EditorState | null {
    return view?.state ?? null;
  }

  /** Ersetzt den ganzen Text, z. B. nach dem Neuladen von der Platte, ohne den Verlauf zu verlieren. */
  export function replaceText(text: string) {
    if (!view) return;
    const head = Math.min(view.state.selection.main.head, view.state.toText(text).length);
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text }, selection: { anchor: head } });
  }
</script>

<div class="host" bind:this={host}></div>

<style>
  .host { height: 100%; min-height: 0; overflow: hidden; }
  .host :global(.cm-editor) { height: 100%; }
  .host :global(.cm-editor.cm-focused) { outline: none; }
</style>
