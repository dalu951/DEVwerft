# ADR-0062: Posteingang „Wartet auf dich“ über alle Projekte

- **Status:** angenommen (2026-12-23), ergänzt ADR-0026, ADR-0039, ADR-0049 und ADR-0051
- **Kontext:** Wartete ein Agent auf eine Antwort, sah man das nur in seiner Sitzung. Freigaben,
  Budgetstopps, rote CI, geprüfte Pull Requests und Ergebnisse standen in verschiedenen Bereichen
  verschiedener Projekte. Wer nicht hinsah, ließ Arbeit stehen, ohne es zu merken.
- **Entscheidung:**
  - **Eine Liste, kein zweites Gedächtnis.** `inbox::sources` baut die Einträge jedes Mal aus dem
    Stand der Bereiche. Beantwortetes verschwindet deshalb von selbst, egal wo die Antwort herkam.
    Gespeichert werden nur Ergebnisse, Abgehaktes, Schlummern und Einstellungen (`inbox.json`).
  - **Fünf Arten:** Frage, Freigabe, rote CI, Prüfung, Fertig. Jede Ursache hat eine Kennung und
    erscheint einmal. Ein gemeinsames Budget ist ein Eintrag, nicht einer je Projekt.
  - **Fragen und Freigaben lassen sich nicht abhaken,** nur beantworten oder verschieben. Sonst
    stünde Arbeit still, die niemand mehr sieht.
  - **Ergebnisse gelten als gesehen,** wenn ihre Sitzung oder ihr Ablauf im Vordergrund offen ist.
  - **Mitteilungen auf dem Rechner** kommen einmal je Eintrag und nur, wenn das Fenster nicht im
    Vordergrund ist. Sie nennen das Projekt, aber keine Texte von Dritten.
  - **Hinweise aufs Handy über ntfy** sind aus, bis der Mensch sie einschaltet. Die Nachricht ist
    immer derselbe Satz. `push::send` bekommt den Eintrag gar nicht erst und kann ihn deshalb nicht
    verraten. Sie geht frühestens nach einer Minute hinaus und höchstens alle fünf Minuten.
  - **Ein Thema ist wie ein Passwort.** DEVwerft schlägt ein zufälliges ohne Bezug zur App vor. Der
    Zugriffsschlüssel liegt im Schlüsselbund und wird gelöscht, wenn sich der Server ändert.
- **Verworfen:** ein eigener Push-Dienst (bräuchte einen Server des Projekts) und Einzelheiten in der
  Handy-Nachricht (ntfy.sh könnte sie lesen).
- **Folgen und Grenzen:**
  - ntfy sieht Zeitpunkt, Internetadresse und den Titel „DEVwerft“, auch wenn der Inhalt leer bleibt.
  - Der Rechner muss an sein und DEVwerft laufen.
  - Live fragen kann bisher nur Claude Code (ADR-0026).
  - Eine Prüfung erscheint, solange ihr Ergebnis nicht gesendet und der Pull Request offen ist.
  - Autopilot, Sicherheitswache und Sicherung melden sich weiter selbst.
  - Neue Bereiche, die auf den Menschen warten, brauchen eine Quelle in `inbox::sources` und rufen
    bei Änderungen `commands::inbox::poke`.
