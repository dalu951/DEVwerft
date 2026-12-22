import type { EditorState, Text } from "@codemirror/state";
import { normalizeEditorPrefs, relativeTo, type EditorPrefs } from "./files";

export * from "./files";

const PREFS_KEY = "devwerft.editor";

function loadEditorPrefs(): EditorPrefs {
  try {
    const raw = globalThis.localStorage?.getItem(PREFS_KEY);
    if (!raw) return normalizeEditorPrefs({});
    return normalizeEditorPrefs(JSON.parse(raw) as Partial<EditorPrefs>);
  } catch {
    return normalizeEditorPrefs({});
  }
}

class EditorPrefsStore {
  value = $state<EditorPrefs>(loadEditorPrefs());

  update(patch: Partial<EditorPrefs>) {
    this.value = normalizeEditorPrefs({ ...this.value, ...patch });
    try {
      globalThis.localStorage?.setItem(PREFS_KEY, JSON.stringify(this.value));
    } catch {
      // Speicher voll oder gesperrt: nur im Arbeitsspeicher behalten.
    }
  }
}

export const editorPrefs = new EditorPrefsStore();

/** Ein geöffneter Tab. `state` hält Text, Auswahl und Rückgängig-Verlauf von CodeMirror. */
export interface Tab {
  path: string;
  /** Stand auf der Platte beim letzten Laden oder Speichern. */
  version: string;
  /** Gespeicherter Text, zum Erkennen ungespeicherter Änderungen. */
  saved: Text | null;
  dirty: boolean;
  /** Zeilenende der Datei, damit Windows-Dateien so bleiben. */
  lineSeparator: "\n" | "\r\n";
  binary: boolean;
  tooLarge: boolean;
  /** Die Datei wurde außerhalb geändert, während hier ungespeicherte Änderungen liegen. */
  conflict: boolean;
  /** Die Datei gibt es auf der Platte nicht mehr. */
  gone: boolean;
  state: EditorState | null;
}

interface ProjectEditor {
  tabs: Tab[];
  active: string | null;
}

/** Ziel eines Sprungs in den Editor; `seq` macht gleiche Ziele unterscheidbar. */
export interface Jump {
  root: string;
  path: string;
  line: number;
  column: number;
  seq: number;
}

/**
 * Offene Tabs je Projekt. Sie bleiben erhalten, wenn man den Bereich wechselt,
 * damit ungespeicherte Änderungen nicht verloren gehen.
 */
class Editors {
  byProject = $state<Record<string, ProjectEditor>>({});
  jump = $state<Jump | null>(null);
  #seq = 0;

  for(root: string): ProjectEditor {
    if (!this.byProject[root]) this.byProject[root] = { tabs: [], active: null };
    return this.byProject[root];
  }

  /** Gibt es irgendwo ungespeicherte Änderungen? */
  dirtyCount(root: string): number {
    return this.byProject[root]?.tabs.filter((t) => t.dirty).length ?? 0;
  }

  /**
   * Öffnet eine Datei an einer Zeile. `path` darf relativ zum Projekt oder absolut sein.
   * Die Seite wechselt daraufhin in den Bereich „Dateien“.
   */
  openAt(root: string, path: string, line = 1, column = 1) {
    const rel = relativeTo(root, path);
    if (rel === null) return;
    this.jump = { root, path: rel, line: Math.max(1, line), column: Math.max(1, column), seq: ++this.#seq };
  }
}

export const editors = new Editors();

/** Bequemer Einstieg für andere Bereiche (Git, Prüfen, Reviews). */
export function openInEditor(root: string, path: string, line = 1, column = 1) {
  editors.openAt(root, path, line, column);
}

