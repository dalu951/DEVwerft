# ADR-0092: Ablaufplan für Schwachstellen, Nachweise je Release

- **Status:** angenommen (2026-12-24), ergänzt ADR-0010, ADR-0020 und ADR-0047
- **Kontext:** Seit 11.09.2026 müssen Hersteller in der EU ausgenutzte Schwachstellen binnen 24 Stunden
  melden. Ob das für DEVwerft gilt, ist rechtlich offen. Einen privaten Meldeweg gab es, aber keinen Plan
  für den Tag, an dem jemand ihn nutzt. Wer ein Paket lädt, konnte außerdem weder seine Herkunft
  noch seinen Inhalt nachprüfen, denn für Windows und macOS fehlt ein Herstellerzertifikat.
- **Optionen für die Stückliste:** Syft oder `cargo-cyclonedx` mit `npm sbom` (liefern auch Lizenzen und
  Abhängigkeiten untereinander, sind aber weitere Programme, die Nutzer für ihre Produkte installieren
  müssten) · die vorhandenen Leser der Sperrdateien (ADR-0047) nutzen
- **Entscheidung:**
  - **Plan:** [`docs/schwachstellen.md`](../schwachstellen.md) mit Fristen, Zuständigkeit und Vorlagen. Er folgt
    vorsorglich den Fristen der EU und sagt offen, dass die Pflicht ungeklärt ist. Gemeldet wird nur
    nach ausdrücklicher Entscheidung des Betreibers.
  - **Unterstützungsdauer:** Korrekturen für die neueste Version. Ein Zeitraum ist nicht festgelegt, und
    `SECURITY.md` sagt das auch so.
  - **Stückliste:** `care::bill_of_materials` schreibt CycloneDX 1.6 aus denselben Sperrdateien wie der
    Sicherheits-Scan, für DEVwerft und für gebaute Produkte. Was fehlt, steht darin
    (`compositions: incomplete`, `devwerft:not-covered`). Beim Release ist eine Lücke ein Fehler.
  - **Für Produkte gilt ein gesicherter Stand,** nie der offene Ordner: Die Version in der Liste ist
    der Commit. Mitveröffentlicht wird sie nicht, sonst wüssten Angreifer, welche Version einer
    Bibliothek auf der Seite läuft.
  - **Herkunftsnachweis:** `actions/attest` unterschreibt die Prüfsummen aller Pakete mit der Identität des
    Workflows, ohne eigenen Schlüssel. Er liegt auch als Datei beim Release.
  - **Getrennte Rechte:** Unterschreiben darf nur der Job `proof`, der nichts baut. Er vergleicht die
    Release-Seite mit den Dateien der Bau-Jobs und bricht ab, wenn dort etwas anderes liegt. Ohne
    Nachweise wird nichts veröffentlicht.
  - **Probeläufe von Hand** bekommen echte Nachweise, damit sich der Weg ohne Release prüfen lässt.
    Die Anleitung verlangt deshalb den Tag (`--source-ref`). Pull Requests bekommen keinen.
- **Grenzen:**
  - Die Stückliste nennt keine Beziehungen der Pakete untereinander, Lizenzen erst seit ADR-0131. Sie enthält auch
    Werkzeuge zum Bauen, aber keine mitgelieferten C-Quellen und keine Systembibliotheken.
  - Einträge im öffentlichen Verzeichnis von Sigstore lassen sich nicht löschen. Sie enthalten
    Repository, Workflow, Commit, Dateinamen und Prüfsummen.
  - In einem privaten Repository braucht `actions/attest` GitHub Enterprise. Würde DEVwerft wieder privat,
    bräche das Release dort ab.
  - Store-Paket und Handy-App bekommen noch keine Nachweise.
- **Folgen:** Ein Release dauert wenige Minuten länger und erscheint nur vollständig. Ein neuer Leser in
  `care::lockfiles` verbessert Sicherheits-Scan und Stückliste zugleich.
