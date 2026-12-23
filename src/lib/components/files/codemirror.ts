// CodeMirror 6 für den Editor: Grundausstattung, Sprachen nach Dateiendung, Sprungmarke.

import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import {
  bracketMatching,
  defaultHighlightStyle,
  foldGutter,
  foldKeymap,
  indentOnInput,
  indentUnit,
  LanguageSupport,
  StreamLanguage,
  syntaxHighlighting,
  type StreamParser,
} from "@codemirror/language";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { Compartment, EditorState, RangeSet, RangeSetBuilder, StateEffect, StateField, type Extension } from "@codemirror/state";
import { oneDark } from "@codemirror/theme-one-dark";
import {
  crosshairCursor,
  Decoration,
  drawSelection,
  dropCursor,
  EditorView,
  gutter,
  GutterMarker,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  rectangularSelection,
  type DecorationSet,
} from "@codemirror/view";
import type { BlameNote } from "#lib/insight";

type Loader = () => Promise<Extension>;

const legacy = (load: () => Promise<StreamParser<unknown>>): Loader => async () =>
  new LanguageSupport(StreamLanguage.define(await load()));

// Sprachen werden erst geladen, wenn eine passende Datei aufgeht.
const byExtension: Record<string, Loader> = {
  js: async () => (await import("@codemirror/lang-javascript")).javascript(),
  mjs: async () => (await import("@codemirror/lang-javascript")).javascript(),
  cjs: async () => (await import("@codemirror/lang-javascript")).javascript(),
  jsx: async () => (await import("@codemirror/lang-javascript")).javascript({ jsx: true }),
  ts: async () => (await import("@codemirror/lang-javascript")).javascript({ typescript: true }),
  mts: async () => (await import("@codemirror/lang-javascript")).javascript({ typescript: true }),
  tsx: async () => (await import("@codemirror/lang-javascript")).javascript({ typescript: true, jsx: true }),
  rs: async () => (await import("@codemirror/lang-rust")).rust(),
  py: async () => (await import("@codemirror/lang-python")).python(),
  html: async () => (await import("@codemirror/lang-html")).html(),
  htm: async () => (await import("@codemirror/lang-html")).html(),
  svelte: async () => (await import("@codemirror/lang-html")).html(),
  vue: async () => (await import("@codemirror/lang-html")).html(),
  css: async () => (await import("@codemirror/lang-css")).css(),
  scss: async () => (await import("@codemirror/lang-css")).css(),
  json: async () => (await import("@codemirror/lang-json")).json(),
  md: async () => (await import("@codemirror/lang-markdown")).markdown(),
  markdown: async () => (await import("@codemirror/lang-markdown")).markdown(),
  yml: async () => (await import("@codemirror/lang-yaml")).yaml(),
  yaml: async () => (await import("@codemirror/lang-yaml")).yaml(),
  sql: async () => (await import("@codemirror/lang-sql")).sql(),
  java: async () => (await import("@codemirror/lang-java")).java(),
  c: async () => (await import("@codemirror/lang-cpp")).cpp(),
  h: async () => (await import("@codemirror/lang-cpp")).cpp(),
  cpp: async () => (await import("@codemirror/lang-cpp")).cpp(),
  hpp: async () => (await import("@codemirror/lang-cpp")).cpp(),
  go: async () => (await import("@codemirror/lang-go")).go(),
  php: async () => (await import("@codemirror/lang-php")).php(),
  xml: async () => (await import("@codemirror/lang-xml")).xml(),
  svg: async () => (await import("@codemirror/lang-xml")).xml(),
  toml: legacy(async () => (await import("@codemirror/legacy-modes/mode/toml")).toml),
  sh: legacy(async () => (await import("@codemirror/legacy-modes/mode/shell")).shell),
  bash: legacy(async () => (await import("@codemirror/legacy-modes/mode/shell")).shell),
  zsh: legacy(async () => (await import("@codemirror/legacy-modes/mode/shell")).shell),
  ps1: legacy(async () => (await import("@codemirror/legacy-modes/mode/powershell")).powerShell),
  rb: legacy(async () => (await import("@codemirror/legacy-modes/mode/ruby")).ruby),
  lua: legacy(async () => (await import("@codemirror/legacy-modes/mode/lua")).lua),
  swift: legacy(async () => (await import("@codemirror/legacy-modes/mode/swift")).swift),
  kt: legacy(async () => (await import("@codemirror/legacy-modes/mode/clike")).kotlin),
  cs: legacy(async () => (await import("@codemirror/legacy-modes/mode/clike")).csharp),
  dart: legacy(async () => (await import("@codemirror/legacy-modes/mode/clike")).dart),
  gd: legacy(async () => (await import("@codemirror/legacy-modes/mode/python")).python),
  ini: legacy(async () => (await import("@codemirror/legacy-modes/mode/properties")).properties),
  env: legacy(async () => (await import("@codemirror/legacy-modes/mode/properties")).properties),
};

const byName: Record<string, Loader> = {
  dockerfile: legacy(async () => (await import("@codemirror/legacy-modes/mode/dockerfile")).dockerFile),
  makefile: legacy(async () => (await import("@codemirror/legacy-modes/mode/shell")).shell),
  "cargo.lock": byExtension.toml,
};

/** Lädt die passende Sprache, oder nichts für Klartext. */
export async function languageFor(path: string): Promise<Extension> {
  const name = (path.split("/").pop() ?? "").toLowerCase();
  const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : "";
  const loader = byName[name] ?? byExtension[ext];
  if (!loader) return [];
  try {
    return await loader();
  } catch {
    return [];
  }
}

/** Kurzname der Sprache für die Statuszeile. */
export function languageLabel(path: string): string {
  const name = (path.split("/").pop() ?? "").toLowerCase();
  const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : "";
  const labels: Record<string, string> = {
    js: "JavaScript", mjs: "JavaScript", cjs: "JavaScript", jsx: "JSX", ts: "TypeScript", mts: "TypeScript",
    tsx: "TSX", rs: "Rust", py: "Python", html: "HTML", svelte: "Svelte", vue: "Vue", css: "CSS", scss: "SCSS",
    json: "JSON", md: "Markdown", yml: "YAML", yaml: "YAML", sql: "SQL", java: "Java", c: "C", h: "C",
    cpp: "C++", go: "Go", php: "PHP", xml: "XML", svg: "SVG", toml: "TOML", sh: "Shell", bash: "Shell",
    kt: "Kotlin", cs: "C#", dart: "Dart", rb: "Ruby", lua: "Lua", swift: "Swift", gd: "GDScript",
  };
  if (name === "dockerfile") return "Dockerfile";
  if (name === "makefile") return "Makefile";
  return labels[ext] ?? "Text";
}

/** Erkennt die Einrückung einer Datei (Tabs oder die kleinste Leerzeichenzahl). */
export function detectIndent(text: string): string {
  let tabs = 0;
  let smallest = 0;
  for (const line of text.split("\n", 2000)) {
    if (line.startsWith("\t")) tabs++;
    const spaces = /^( +)\S/.exec(line)?.[1].length ?? 0;
    if (spaces >= 2 && (smallest === 0 || spaces < smallest)) smallest = spaces;
  }
  if (tabs > 0 && tabs >= (smallest ? 1 : 0)) return "\t";
  return " ".repeat(smallest === 0 ? 2 : Math.min(smallest, 8));
}

// Kurz hervorgehobene Zeile nach einem Sprung.
export const flashLine = StateEffect.define<number | null>();
const flashMark = Decoration.line({ class: "cm-jump-line" });

const flashField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    value = value.map(tr.changes);
    for (const effect of tr.effects) {
      if (effect.is(flashLine)) {
        value = effect.value === null ? Decoration.none : Decoration.set([flashMark.range(effect.value)]);
      }
    }
    return value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

const lightTheme = EditorView.theme({
  "&": { height: "100%", fontSize: "13px", backgroundColor: "#fff" },
  ".cm-scroller": { fontFamily: "ui-monospace, SFMono-Regular, Menlo, monospace", lineHeight: "1.55" },
  ".cm-gutters": { backgroundColor: "#fafafa", color: "#a1a1aa", borderRight: "1px solid #f4f4f5" },
  ".cm-activeLine": { backgroundColor: "#f8fafc" },
  ".cm-activeLineGutter": { backgroundColor: "#f4f4f5", color: "#52525b" },
  ".cm-jump-line": { backgroundColor: "#fef9c3", transition: "background-color .6s" },
});

const darkExtras = EditorView.theme(
  {
    "&": { height: "100%", fontSize: "13px" },
    ".cm-scroller": { fontFamily: "ui-monospace, SFMono-Regular, Menlo, monospace", lineHeight: "1.55" },
    ".cm-jump-line": { backgroundColor: "#422006" },
  },
  { dark: true },
);

export function prefersDark(): boolean {
  const attr = globalThis.document?.documentElement?.getAttribute("data-theme");
  if (attr === "dark") return true;
  if (attr === "light") return false;
  return typeof matchMedia !== "undefined" && matchMedia("(prefers-color-scheme: dark)").matches;
}

export const fontSizeCompartment = new Compartment();
export const wordWrapCompartment = new Compartment();
export const tabSizeCompartment = new Compartment();
export const themeCompartment = new Compartment();

export function themeExtension(dark: boolean): Extension {
  return dark ? [oneDark, darkExtras] : lightTheme;
}

export function reconfigureTheme(view: EditorView, dark: boolean) {
  view.dispatch({
    effects: themeCompartment.reconfigure(themeExtension(dark)),
  });
}

export function fontSizeExtension(fontSize: number): Extension {
  const clamped = Math.min(18, Math.max(12, Math.round(fontSize || 13)));
  return EditorView.theme({ "&": { fontSize: `${clamped}px` } });
}

export function wordWrapExtension(wordWrap: boolean): Extension {
  return wordWrap ? EditorView.lineWrapping : [];
}

export function tabSizeExtension(tabSize: 2 | 4): Extension {
  return [EditorState.tabSize.of(tabSize), indentUnit.of(" ".repeat(tabSize))];
}

export function reconfigurePrefs(view: EditorView, prefs: { fontSize: number; wordWrap: boolean; tabSize: 2 | 4 }) {
  view.dispatch({
    effects: [
      fontSizeCompartment.reconfigure(fontSizeExtension(prefs.fontSize)),
      wordWrapCompartment.reconfigure(wordWrapExtension(prefs.wordWrap)),
      tabSizeCompartment.reconfigure(tabSizeExtension(prefs.tabSize)),
    ],
  });
}

// Herkunft je Zeile (ADR-0080): eine eigene Spalte links vom Text.
const blameCompartment = new Compartment();

class BlameMark extends GutterMarker {
  constructor(readonly note: BlameNote) {
    super();
  }
  override eq(other: BlameMark) {
    return other.note.commit === this.note.commit && other.note.text === this.note.text;
  }
  override toDOM() {
    const node = document.createElement("span");
    node.textContent = this.note.text || "\u00a0";
    node.title = this.note.title;
    return node;
  }
}

/** Zeigt die Herkunft an oder nimmt sie mit `null` weg. Neue Zeilen bleiben leer. */
export function showBlame(view: EditorView, notes: (BlameNote | null)[] | null, onPick: (commit: string) => void) {
  if (!notes) {
    view.dispatch({ effects: blameCompartment.reconfigure([]) });
    return;
  }
  const doc = view.state.doc;
  const builder = new RangeSetBuilder<GutterMarker>();
  notes.slice(0, doc.lines).forEach((note, i) => {
    const from = doc.line(i + 1).from;
    if (note) builder.add(from, from, new BlameMark(note));
  });
  const marks = builder.finish();
  // Beim Tippen wandern die Angaben mit ihren Zeilen.
  const field = StateField.define<RangeSet<GutterMarker>>({
    create: () => marks,
    update: (value, tr) => value.map(tr.changes),
  });
  const column = gutter({
    class: "cm-blame",
    markers: (v) => v.state.field(field),
    domEventHandlers: {
      click(v, line) {
        let commit = "";
        v.state.field(field).between(line.from, line.from, (_from, _to, mark) => {
          commit = (mark as BlameMark).note.commit;
        });
        if (commit) onPick(commit);
        return Boolean(commit);
      },
    },
  });
  view.dispatch({ effects: blameCompartment.reconfigure([field, column, blameTheme]) });
}

const blameTheme = EditorView.theme({
  ".cm-blame": { width: "190px", cursor: "pointer", fontSize: "11.5px", borderRight: "1px solid var(--border)" },
  ".cm-blame .cm-gutterElement": { padding: "0 8px", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", color: "var(--text-muted)" },
  ".cm-blame .cm-gutterElement:hover": { color: "var(--accent)" },
});

export interface EditorOptions {
  text: string;
  language: Extension;
  lineSeparator: string;
  indent: string;
  readOnly?: boolean;
  dark?: boolean;
  fontSize?: number;
  wordWrap?: boolean;
  tabSize?: 2 | 4;
  onSave: () => void;
  onChange: (state: EditorState) => void;
}

/** Baut einen neuen Editorzustand mit allem, was der Editor braucht. */
export function createState(options: EditorOptions): EditorState {
  const tabSize: 2 | 4 = options.tabSize === 4 ? 4 : 2;
  return EditorState.create({
    doc: options.text,
    extensions: [
      blameCompartment.of([]),
      lineNumbers(),
      highlightActiveLineGutter(),
      highlightSpecialChars(),
      history(),
      foldGutter(),
      drawSelection(),
      dropCursor(),
      EditorState.allowMultipleSelections.of(true),
      EditorState.lineSeparator.of(options.lineSeparator),
      EditorState.readOnly.of(options.readOnly ?? false),
      tabSizeCompartment.of([EditorState.tabSize.of(tabSize), indentUnit.of(options.indent)]),
      wordWrapCompartment.of(wordWrapExtension(options.wordWrap ?? false)),
      fontSizeCompartment.of(fontSizeExtension(options.fontSize ?? 13)),
      indentOnInput(),
      syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
      bracketMatching(),
      closeBrackets(),
      autocompletion(),
      rectangularSelection(),
      crosshairCursor(),
      highlightActiveLine(),
      highlightSelectionMatches(),
      flashField,
      keymap.of([
        { key: "Mod-s", preventDefault: true, run: () => (options.onSave(), true) },
        ...closeBracketsKeymap,
        ...defaultKeymap,
        ...searchKeymap,
        ...historyKeymap,
        ...foldKeymap,
        ...completionKeymap,
        indentWithTab,
      ]),
      themeCompartment.of(themeExtension(options.dark ?? false)),
      options.language,
      EditorView.updateListener.of((update) => {
        if (update.docChanged || update.selectionSet) options.onChange(update.state);
      }),
    ],
  });
}

/** Setzt den Cursor auf Zeile/Spalte (ab 1), scrollt mittig hin und hebt die Zeile kurz hervor. */
export function revealLine(view: EditorView, line: number, column = 1, length = 0) {
  const doc = view.state.doc;
  const target = doc.line(Math.min(Math.max(1, line), doc.lines));
  const from = Math.min(target.from + Math.max(0, column - 1), target.to);
  const to = Math.min(from + length, target.to);
  view.dispatch({
    selection: { anchor: from, head: to },
    effects: [EditorView.scrollIntoView(from, { y: "center" }), flashLine.of(target.from)],
  });
  view.focus();
  setTimeout(() => {
    if (view.dom.isConnected) view.dispatch({ effects: flashLine.of(null) });
  }, 1600);
}
