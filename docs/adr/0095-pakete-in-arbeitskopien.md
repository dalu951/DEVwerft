# ADR-0095: Pakete in Arbeitskopien vor den Prüfungen einspielen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0052, ADR-0076, ADR-0077, ADR-0083 und ADR-0088
- **Kontext:** Eine frische Git-Arbeitskopie enthält keine installierten Pakete. Arbeitete ein Agent dort
  Kommentare eines Pull Requests ab, standen Node-Tests danach als „nicht gelaufen“ da, und Python-Tests
  scheiterten an fehlenden Modulen, als wäre der Code falsch. So sah es aus:

  | Ablauf | Führt Code aus einer Kopie aus | Lücke |
  |---|---|---|
  | Kommentare in Pull Requests | ja | ja, es lief nie eine Einrichtung |
  | Automation nach Zeitplan | ja | ja, solange für Arbeitskopien nichts eingestellt war |
  | Automation nach Issue, Kommentar, CI | nein, Fremde schreiben mit | nein, bleibt so |
  | Testprobe mit eingebauten Fehlern | ja | nur Python mit `requirements.txt` |
  | Versionssprünge | ja | nein, richtet selbst ein |
  | Parallele Agenten | der Agent selbst | nein, ADR-0076 |
  | Prüfung eingehender Pull Requests | nein, liest nur den Diff | nein |
  | CI-Wächter, „Feature bauen“ | im Projektordner | nein, keine Kopie |

- **Entscheidung:**
  - **`Checker::supply` vor den Prüfungen:** `copies::Supplier` spielt ein, was die Paketlisten der Kopie
    nennen, einmal vor dem Agenten und danach nur, wenn sich die Listen geändert haben. Es gelten die
    Einstellungen aus ADR-0076. Ohne sie reichen die Sperrdateien (npm, pnpm, Yarn, Bun, uv, Poetry) und
    für Python `requirements*.txt` in einer eigenen `.venv`. Rust und Go laden selbst nach.
  - **Installationsskripte bleiben aus,** auch bei Yarn, das nicht auf die Angabe für npm hört. Einzige
    Ausnahme: Hat der Mensch für Arbeitskopien einen Befehl eingestellt und lief er nach Zeitplan schon,
    läuft er genauso noch einmal. Scheitert eine Prüfung und wollten Pakete Skripte ausführen, erfährt
    der Agent das, damit er keinen Fehler sucht, den es nicht gibt.
  - **Wartefrist auch für den Stand des Pull Requests:** Bisher zählte nur, was der Agent hinzufügt. Jetzt
    vergleicht `PackageGate::compared_to` die Kopie zusätzlich mit dem Projektordner. Was der Pull Request
    mitbringt und zu jung, unbekannt oder als Schadsoftware gemeldet ist, wird nicht geholt, und aus der
    Kopie läuft dann gar kein Code, auch nicht in Rust.
  - **Abgeschottet:** Alles läuft über `run_apart`, also `sandbox::command`. Nennt der eingestellte Befehl
    Skripte aus dem Projekt, gilt vorher die Vertrauensprüfung (ADR-0051).
  - **Kein falsches Rot:** Klappt die Installation nicht, laufen nur die betroffenen Prüfungen nicht, und
    der Grund steht in der Oberfläche. Hat sie schon geklappt und scheitert nach Änderungen des Agenten,
    ist das sein Fehler, und er bessert nach.
  - **Keine Spuren:** Dateien, die beim Einspielen entstehen, zählen nicht als Arbeit des Agenten.
- **Verworfen:**
  - *`node_modules` aus dem Projekt verlinken oder kopieren:* Der Stand des Pull Requests kann andere
    Pakete brauchen, und ein Agent könnte über den Verweis das Projekt ändern.
  - *Den Agenten installieren lassen:* Er kennt die Wartefrist nicht.
  - *Automationen nach Ereignissen einbeziehen:* Dort startet DEVwerft absichtlich keinen Code.
- **Grenzen:**
  - Pakete, die ihr Installationsskript brauchen (selbst übersetzte Module), funktionieren in der Kopie
    nicht. Ihre Tests werden dann rot.
  - Python-Pakete ohne fertiges Wheel führen beim Bauen eigenen Code aus. Den hält nur die Abschottung.
  - `requirements.txt` ohne feste Versionen: Die Wartefrist beachtet pip erst ab Version 26.
  - Einstellungen eines Projekts wie `.npmrc` oder `yarnPath` in `.yarnrc.yml` gelten auch hier und
    können Programme bestimmen. Auch dafür gibt es die Abschottung.
  - Pakete direkt aus Git oder von einer Adresse beurteilt die Wartefrist nicht (ADR-0052).
- **Folgen:** Wer Prüfungen in einer Arbeitskopie laufen lässt, gibt dem `SystemChecker` einen
  `Supplier` mit und geht über `automation::work::revise`. Steht die Kopie auf einem fremden Stand, kommt
  `compared_to` dazu.
