# ADR-0139: Neue Auslöser für Automationen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0077 und ADR-0121
- **Kontext:** Automationen liefen an Wochentagen oder bei neuen Issues, Kommentaren und CI-Läufen. Vieles,
  worauf ein Mensch wartet, geschieht aber anderswo: Das Produkt fällt aus, eine Version erscheint, die
  Repo-Pflege ist durch, oder eine andere Automation hat gerade den Bericht geschrieben, den die nächste
  braucht.
- **Optionen:** Webhooks (brauchen einen Server, siehe ADR-0077) · alles über die Zeitstempel der Quellen
  vergleichen (Uhren gehen falsch, und nicht jeder Dienst nennt den Zeitpunkt des Zusammenführens) · je
  Quelle merken, was schon gezählt ist
- **Entscheidung:**
  - **Sechs neue Auslöser:** ein Tag im Monat, zusammengeführter Pull Request, neue Version, Produkt gestört
    oder wieder da, Repo-Pflege fertig, andere Automation fertig.
  - **Genau einmal, über Nummern und Namen statt über die Uhr.** `events::Seen` hält je Auslöser fest, was
    gezählt ist, und steht im selben Schreibvorgang wie der Lauf (`claim_events`). Stürzt die App danach ab,
    gilt der Lauf als unterbrochen und beginnt nicht neu.
    - *Zusammengeführt:* die offenen Pull Requests und die höchste Nummer. Was nicht mehr offen ist, wird
      einzeln nachgeschlagen, denn geschlossen heißt nicht zusammengeführt.
    - *Version:* die bekannten Tags. DEVwerft holt sie vorher. Vorabversionen, andere und verschobene Tags
      zählen nicht.
    - *Produkt:* Der Wächter (ADR-0073) nummeriert jeden Wechsel (`uptime::Turn`). Eine Störung ist ein
      Wechsel, auch wenn sich der Fehler ändert oder eine neue Fassung online geht.
    - *Pflege:* Beginn und Ende der letzten gesehenen Prüfung im Verlauf des Autopiloten.
    - *Andere Automation:* die Nummer des Laufs. Nur fertige Läufe geben weiter, gescheiterte, angehaltene
      und Probeläufe nicht.
  - **Kürzere Monate nehmen ihren letzten Tag.** Der 31. ist deshalb zugleich „am letzten Tag des Monats“.
  - **Ketten haben höchstens drei Glieder und nie einen Kreis** (`automation::chain`). Geprüft wird beim
    Anlegen, Ändern und Einschalten, denn die Datei könnte aus einer Sicherung stammen. Das Formular bietet
    nur an, was passt. Wird die Vorgängerin gelöscht, sagt die wartende, dass sie eine andere braucht.
  - **Der Bericht der Vorgängerin geht als fremder Text mit** (ADR-0046): Ein Agent kann darin wiedergeben,
    was er in einem Issue las. Die nächste arbeitet in ihrer eigenen Arbeitskopie. Wie die der Vorgängerin
    heißt und welche Dateien sie änderte, steht dabei.
  - **Freie Hand nur ohne Worte anderer.** „Selbstständig“, die eingerichtete Arbeitskopie und Prüfungen
    danach gibt es bei Terminen und beim Produkt. Dort schreibt DEVwerft den Anlass selbst. Überall sonst
    gilt, was ADR-0077 für Ereignisse festlegt.
- **Folgen und Grenzen:**
  - Alles läuft nur, solange der Rechner an ist und DEVwerft läuft. Eine Störung, die in der Zwischenzeit
    begann und endete, sieht niemand.
  - Je Blick zählen die 100 jüngsten Pull Requests und alle, die vorher offen waren. Der Autopilot hebt
    zehn Prüfungen auf.
  - Was zwischen zwei Blicken zusammenkommt, wird wie bisher ein einziger Lauf mit mehreren Anlässen.
  - Neue Commits und neue Pull Requests sind weiterhin kein Auslöser.
  - Wer einen Auslöser ergänzt, braucht `Trigger`, `Cause`, `Seen`, `words::events` und eine Entscheidung in
    `Trigger::is_foreign` und `Cause::is_trusted`.
