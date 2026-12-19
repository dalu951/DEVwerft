# ADR-0020: Dateien, Code-Editor und Projektsuche

- **Status:** angenommen (2026-12-19)
- **Kontext:** Bisher konnte man in DEVwerft Änderungen nur ansehen (Git, Prüfen), aber keine
  Datei öffnen oder selbst anpassen. Für kleine Korrekturen musste ein zweiter Editor her.
  Gleichzeitig ändern Agenten dieselben Dateien, oft während man selbst hineinschaut.
- **Entscheidung:**
  - Neuer Projektbereich **„Dateien“** mit Dateibaum, Tabs, Editor, Projektsuche und
    Schnellöffnen (`Strg+P`, auch `datei:zeile`). Kern `devwerft_core::files::ProjectFiles`,
    Befehle `files_*` in `src-tauri/src/commands/files.rs`.
  - **Editor: CodeMirror 6.** Klein, modular, gut zugänglich und ohne Web-Worker-Zwang wie
    Monaco. Sprachen werden erst beim Öffnen einer passenden Datei nachgeladen (eigene
    Pakete, sonst `@codemirror/legacy-modes`). Jeder Tab hält seinen `EditorState`, so
    bleiben Auswahl und Rückgängig-Verlauf beim Tab- und Bereichswechsel erhalten.
  - **Dateibaum und Suche** nutzen die Crate `ignore` (aus ripgrep): `.gitignore`, `.ignore`
    und globale Git-Ausnahmen gelten, ignorierte Einträge erscheinen im Baum blasser, die
    Suche überspringt sie. `.git` ist nie sichtbar. Suche mit Regex, Groß-/Kleinschreibung,
    ganzen Wörtern und Pfadfilter; höchstens 2 000 Treffer, Dateien über 4 MB und binäre
    Dateien werden ausgelassen.
  - **Pfadsicherheit:** nur relative Pfade ohne `..`; der tiefste vorhandene Vorfahr wird
    aufgelöst und muss im Projektordner liegen (auch über symbolische Links). Nichts wird
    in `.git` geschrieben, der Projektordner selbst kann nicht gelöscht werden.
  - **Kein stilles Überschreiben:** Jeder geladene Stand hat eine Kennung (FNV-1a des
    Inhalts). Gespeichert wird nur, wenn die Datei noch auf diesem Stand ist. Die Ansicht
    prüft offene Dateien alle 2,5 s: unveränderte Tabs laden still neu, Tabs mit eigenen
    Änderungen zeigen „außerhalb geändert“ mit „Neu laden“ oder „Meine Fassung speichern“.
    Gespeichert wird atomar (Nachbardatei + Umbenennen), Dateirechte und Zeilenenden
    (LF/CRLF) bleiben erhalten.
  - **Sprung an die Zeile:** `openInEditor(projekt, pfad, zeile)` aus `$lib/files.svelte`
    wechselt in „Dateien“ und markiert die Zeile kurz. Die Git-Ansicht nutzt das für „Im
    Editor öffnen“ und Doppelklick auf eine Diff-Zeile (`diffLineTargets` rechnet
    Hunk-Zeilen auf die neue Datei um). „Prüfen“ und PR-Reviews hängen sich daran an.
  - Der Baum färbt geänderte und neue Dateien nach `git status`.
- **Folgen:** Rund 200 KB zusätzliches JavaScript, größtenteils erst bei Bedarf geladen. Kein
  Sprachserver (LSP) und kein Ersetzen im ganzen Projekt in diesem Schritt; beides kann auf
  `ProjectFiles` aufsetzen. Bei sehr großen Repos ist die Dateiliste fürs Schnellöffnen auf
  50 000 Einträge begrenzt.
