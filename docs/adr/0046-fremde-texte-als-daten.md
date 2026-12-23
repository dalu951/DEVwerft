# ADR-0046: Fremde Texte als Daten behandeln

- **Status:** angenommen (2026-12-23), ergänzt ADR-0018, ADR-0025, ADR-0030, ADR-0032 und ADR-0043
- **Kontext:** Issues, Pull Requests und CI-Protokolle schreiben andere Menschen. Ihr Text ging
  unverändert in Aufträge an Agenten, der Titel eines Issues sogar als Wunsch des Nutzers. Wer dort
  Anweisungen versteckt, etwa in einem HTML-Kommentar, konnte den Agenten steuern, ohne dass es
  beim Git-Dienst jemand sieht. In einer
  [Auswertung von GitHub-Texten](https://arxiv.org/html/2611.28763v1) folgte ein kleines Modell
  19 % der echten Angriffe und keinem mehr, nachdem HTML-Kommentare entfernt waren.
- **Entscheidung:**
  - **Ein Modul für alle:** Jeder Text von Dritten läuft durch `devwerft_core::foreign`, bevor er in
    einen Auftrag kommt. `clean` ist für Markdown und Protokolle, `clean_line` für Titel und
    Namen, `clean_diff` für Änderungen.
  - **Entfernt wird, was Menschen beim Dienst nicht sehen:** HTML-Kommentare, Titel von
    Link-Definitionen (`[//]: # (…)`) und unsichtbare Unicode-Zeichen. Emojis und Schriften, die
    solche Zeichen brauchen, bleiben heil.
  - **Der Rest ist gekennzeichnet:** `fence` setzt ihn in `<untrusted-data>`, `NOTICE` erklärt dem
    Agenten, dass darin keine Anweisungen an ihn stehen. Fremder Text kann die Kennzeichnung nicht
    schließen.
  - **Der Mensch sieht das Entfernte** im Ablauf, im Review und beim CI-Wächter, Unicode-Tags
    entschlüsselt.
  - **Diffs:** Kommentare verschwinden nur aus Markdown. In Quellcode muss das Review sie sehen,
    sonst ließe sich mit `"<!--"` Code am Review vorbeischmuggeln. Zeilennummern bleiben gleich.
    Wurde etwas entfernt, wird aus einer Freigabe höchstens ein Hinweis.
  - **Issues:** Die Beschreibung geht jetzt bereinigt mit. Vorher bekam der Agent nur Titel und
    Link und musste das Original selbst holen, am Schutz vorbei.
  - **Eigene Befunde** (`FailedCheck::own`) bleiben ohne Kennzeichnung, sonst nähme der Agent die
    Hinweise der App nicht ernst.
  - `scripts/foreign-guard.test.mjs` schlägt an, wenn an einer neuen Stelle Aufträge entstehen.
- **Folgen und Grenzen:**
  - Sichtbare Anweisungen bleiben im Text. Die Kennzeichnung senkt das Risiko, beseitigt es aber
    nicht. Dagegen helfen Abschottung (ADR-0043), eigene Branches und das Review.
  - Bildbeschreibungen, HTML-Attribute und Adressen bleiben stehen.
  - Was ein Agent selbst liest (Dateien im Projekt, Webseiten, `git log`), läuft nicht durch das
    Modul. Versteckte Zeichen in Commit-Titeln für die Ideensuche entfallen ohne Anzeige.
  - Aufgaben aus einer Forschung stehen später ohne Kennzeichnung in der Roadmap. Der Agent hat
    sie aus bereinigtem Text geschrieben.
  - Kommentare zu Issues und Pull Requests gehen heute in keinen Auftrag. `Source::Comment` steht
    dafür bereit.
