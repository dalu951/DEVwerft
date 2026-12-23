<script lang="ts">
  import { EditorView } from "@codemirror/view";
  import type { EditorState } from "@codemirror/state";
  import { onDestroy } from "svelte";
  import type { EditorPrefs } from "#lib/files";
  import type { BlameNote } from "#lib/insight";
  import { reconfigurePrefs, reconfigureTheme, revealLine, showBlame } from "./codemirror";
  import { theme } from "#lib/theme.svelte";

  // Zeigt einen Editorzustand an. Beim Tabwechsel wird nur der Zustand getauscht,
  // so bleiben Auswahl und Rückgängig-Verlauf jedes Tabs erhalten.
  let { state, prefs }: { state: EditorState; prefs?: EditorPrefs } = $props();

  let host: HTMLDivElement;
  // Nicht `$state`, weil die Prop `state` heißt und das Rune überdeckt.
  let view: EditorView | null = null;

  function applyTheme() {
    if (view) reconfigureTheme(view, theme.resolved() === "dark");
  }

  $effect(() => {
    if (!view) {
      view = new EditorView({ state, parent: host });
      applyTheme();
    } else if (view.state !== state) {
      view.setState(state);
      applyTheme();
    }
  });

  $effect(() => {
    if (view && prefs) reconfigurePrefs(view, prefs);
  });

  $effect(() => {
    const mode = theme.mode;
    void mode;
    applyTheme();
    if (typeof matchMedia === "undefined") return;
    const mq = matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener?.("change", applyTheme);
    return () => mq.removeEventListener?.("change", applyTheme);
  });

  onDestroy(() => view?.destroy());

  export function reveal(line: number, column = 1, length = 0) {
    if (view) revealLine(view, line, column, length);
  }

  export function focus() {
    view?.focus();
  }

  /** Zeigt die Herkunft je Zeile oder nimmt sie mit `null` weg. */
  export function blame(notes: (BlameNote | null)[] | null, onPick: (commit: string) => void) {
    if (view) showBlame(view, notes, onPick);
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
