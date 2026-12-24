# ADR-0107: Auswahlfragen lassen sich einfach erklären

- **Status:** angenommen (2026-12-24), ergänzt ADR-0026, ADR-0039 und ADR-0062
- **Kontext:** Agenten stellen Fragen mit fertigen Möglichkeiten: in „Mein Produkt“, in freien Sitzungen und
  im Posteingang. Auf den Karten steht oft nur ein Fachwort. Wer nicht programmiert, rät dann oder nimmt die
  Empfehlung, ohne sie zu verstehen.
- **Optionen:** Agenten von vornherein zu längeren Texten anhalten (macht jede Frage lang, und bei freien
  Sitzungen bestimmt der Agent das Format) · ein festes Wörterbuch für Fachwörter (kennt die Frage nicht) ·
  den fragenden Agenten bitten (er arbeitet und wartet auf eine Antwort, nicht auf eine Gegenfrage) · ein
  eigener kurzer Lauf auf Klick
- **Entscheidung:**
  - **„Einfach erklären“ steht unter jeder Auswahlfrage.** Ein Klick startet einen eigenen, nur lesenden Lauf
    (`explain::explain`). Er sagt, worum es geht, was jede Möglichkeit im Alltag bedeutet, wann sie passt, was
    man bedenken sollte und wonach man sich richten kann, wenn man unsicher ist.
  - **Derselbe Agent, der gefragt hat.** Die Frage geht so an keinen weiteren Anbieter. Im Posteingang nennt die
    Unterhaltung ihn.
  - **Die Frage bleibt offen.** Die Erklärung wählt nichts aus, und der wartende Agent erfährt nichts davon.
  - **Passt die Zahl der Erklärungen nicht zu den Möglichkeiten,** gilt die Antwort als unlesbar. Sonst stünde
    ein Text neben der falschen Karte. Der Agent darf einmal nachbessern.
  - **Frage, Möglichkeiten und Thema sind Daten** (`foreign::Source::Agent`): Der Agent kann darin Worte aus
    Issues oder Webseiten wiedergeben.
  - **Budget wie bei jedem Start von Hand** (ADR-0049), Verbrauch unter „Erklärung“. Fertige Erklärungen merkt
    sich die Oberfläche, bis die App endet, damit niemand zweimal wartet und bezahlt.
- **Grenzen:** Am Handy gibt es den Knopf noch nicht, dafür braucht es eine neue Anfrage im Protokoll. Freigaben
  wie „Befehl ausführen?“ erklärt die App bewusst nicht: Dort könnte ein untergeschobener Befehl die Erklärung
  beeinflussen und harmlos wirken. Eine laufende Erklärung lässt sich nicht anhalten. Ob sie stimmt, hängt vom
  Modell ab.
- **Folgen:** Neue Stellen mit Auswahlfragen eines Agenten zeigen `ExplainChoice.svelte`.
