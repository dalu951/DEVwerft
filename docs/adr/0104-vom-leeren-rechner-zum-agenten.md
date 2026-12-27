# ADR-0104: DEVwerft installiert Git, Node.js und den Agenten selbst

- **Status:** angenommen (2026-12-24), ergänzt ADR-0005 und ADR-0061
- **Kontext:** Auf einem Rechner ohne Agenten zeigte die App nur „nicht installiert“. Ohne Git endete „Los
  geht's“ mit `git: No such file or directory (os error 2)`. Wer keine Software entwickelt, hat aber weder
  Git noch Node.js noch einen Agenten und kam über das Terminal nicht hinaus.
- **Optionen:** Paketmanager des Systems wie für Spiele (ADR-0011; braucht Administratorrechte, winget und
  Homebrew fehlen oft) · Installationsskripte der Hersteller (Code aus dem Netz ohne Prüfsumme, braucht eine
  Shell) · alles ins Installationsprogramm packen (über 130 MB mehr für jeden, Lizenzpflichten für Git) ·
  feste Archive der Hersteller in einen eigenen Ordner laden
- **Entscheidung:**
  - **Eigener Ordner, keine Administratorrechte.** Git (Git für Windows, sonst `dugite-native` von GitHub
    Desktop) und Node.js LTS kommen als Archiv vom Hersteller, in fester Fassung und mit SHA-256 aus dem
    Quellcode (`toolbox::packages`). Der Agent kommt mit npm, in der Fassung, mit der DEVwerft geprüft ist
    (ADR-0059). Ort: `~/.local/share/devwerft-werkzeuge`, unter Windows
    `%LOCALAPPDATA%\Programs\DEVwerft-Werkzeuge`. Dort dürfen abgeschottete Agenten lesen.
  - **Eigenes geht vor.** Unsere Ordner stehen im Suchpfad hinten. Nur wenn das System ein unbrauchbares
    Programm gleichen Namens hat (zu altes Node.js, der Platzhalter von Apple), steht unseres vorn.
  - **Ohne Neustart.** `toolbox::activate` nimmt die Ordner ganz am Anfang von `main` in den Suchpfad auf, auch
    solange sie leer sind, dazu die üblichen Ordner der Hersteller. Danach ändert niemand den Suchpfad mehr.
  - **Der Agent meldet sich selbst an.** „Anmelden“ startet `claude auth login` oder `codex login`. DEVwerft
    reicht nur Link und Einmalcode weiter und sieht keine Zugangsdaten. Als abgemeldet gilt nur, wer es
    ausdrücklich sagt; bei Unklarheit hält die App niemanden auf.
  - **Erst sagen, was es braucht.** Vor der Installation steht, welches Konto nötig ist. Der dritte Weg führt
    ohne Konto zum eigenen Modell (ADR-0068). Geführt sind Claude Code und Codex.
  - **Keine rohen Fehler.** `ToolboxError` nennt immer den nächsten Schritt. Die Oberfläche ersetzt bekannte
    Systemmeldungen und entfernt jede Nummer (`plain` in `said.ts`).
- **Grenzen:** DEVwerft erneuert Git und Node.js in seinem Ordner nicht von selbst, neue Fassungen brauchen eine
  neue Version der App. Das Git für Linux braucht `libcurl.so.4` vom System, um mit https-Adressen zu reden. Auf
  32-Bit-Systemen und mit musl (Alpine) bleibt nur der Link zum Hersteller. Agenten im Terminal des Nutzers sind
  nicht zu finden, weil sein Suchpfad unverändert bleibt. Mit echten Konten ist die Anmeldung nicht in der CI
  geprüft, nur mit einer Attrappe.
- **Folgen:** Fehlt ein Programm beim Start, kommt die Meldung aus `ToolboxError::not_started`. Beim Anheben der
  Fassungen `cargo test -p devwerft-core --test toolbox -- echt` ausführen, das lädt und startet die wirklichen
  Archive. Dasselbe läuft täglich in der CI („Agentenversionen“), für Apple Silicon aber nicht: Dort beim
  Anheben selbst ausführen. `e2e/leerer-rechner.test.mjs` geht den ganzen Weg in der gebauten App.
