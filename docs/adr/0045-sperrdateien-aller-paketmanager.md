# ADR-0045: Sperrdateien aller Paketmanager lesen, Ungeprüftes nennen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0010 und ADR-0027
- **Kontext:** Der Abgleich mit OSV las nur `Cargo.lock`, `package-lock.json`, `go.mod` und
  `requirements.txt`. Projekte mit pnpm, Yarn, Composer oder Bundler bekamen „Keine bekannten
  Probleme“, obwohl kein einziges Paket geprüft war. „Mein Produkt“ stützt sein „Fertig“ auf
  dieselbe Prüfung.
- **Optionen:** OSV-Scanner mitliefern (weiteres Programm je Plattform, meldet Übersprungenes
  nicht) · die Paketmanager selbst fragen (müssen installiert sein und führen teils Projektcode
  aus) · Sperrdateien weiter selbst lesen
- **Entscheidung:**
  - **Leser in `care::lockfiles`:** dazu kommen pnpm (Stände 5 bis 9), Yarn 1 und ab 2, Bun
    (`bun.lock`), uv, Poetry, Composer und Bundler, außerdem npm-Sperrdateien im alten Stand 1
    und `npm-shrinkwrap.json`. TOML liest das schon vorhandene `toml_edit`. pnpm und Yarn schreiben ihre
    Dateien immer gleich eingerückt, deshalb genügt zeilenweises Lesen ohne YAML-Paket.
  - **Gesucht wird im ganzen Projekt**, nicht mehr nur drei Ebenen tief. Von Git ignorierte und
    erzeugte Ordner bleiben außen vor.
  - **Jede Prüfung nennt, was offen blieb** (`Unchecked`), mit einem von fünf Gründen: keine
    Sperrdatei, unbekanntes Format, nicht lesbar, keine feste Version, fremde Quelle. Unbekannte
    Sperrdateien fallen über das Namensmuster auf, damit auch künftige Formate nicht still
    durchrutschen.
  - **„Sauber“ heißt vollständig geprüft:** Steht etwas offen oder ist OSV nicht erreichbar, zeigen
    Repo-Pflege, Übersicht und „Mein Produkt“ das an, statt Grün zu melden. Im Autopiloten
    steht es als stiller Befund. Benachrichtigt wird deswegen nicht.
  - **Aufgeteilte Antworten** von OSV (`next_page_token`) werden ganz geholt. Fehlen Antworten, ist
    das ein Fehler und kein sauberes Ergebnis.
- **Grenzen:**
  - „Mein Produkt“ lässt Ungeprüftes nicht reparieren und hält dafür nicht an.
  - `replace` in `go.mod` wird nicht aufgelöst, und vor Go 1.17 fehlen dort indirekte Pakete.
  - Ob eine Sperrdatei noch zum Manifest im selben Ordner passt, wird nicht verglichen.
  - Pakete aus privaten Registries werden unter ihrem Namen abgeglichen, wie bisher.
- **Folgen:** Mehr Projekte zeigen erst einmal „Nicht alles geprüft“. Ein weiterer Paketmanager
  braucht nur einen Leser und eine Zeile in `FORMATS`.
