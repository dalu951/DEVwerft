# ADR-0027: Sicherheitswache mit stündlichem Abgleich der Schwachstellen-Datenbank

- **Status:** angenommen (2026-12-19)
- **Kontext:** Der Sicherheits-Scan (ADR-0010) läuft auf Knopfdruck und im Autopiloten
  (ADR-0018) im Wochen- oder Tagesrhythmus. Neue Schwachstellen erscheinen aber laufend. Wer
  wissen will, ob seine Projekte sicher sind, braucht zwei Dinge: Prüfungen in festen Abständen
  und eine sichtbare Antwort auf „gegen welchen Stand der Datenbank wurde zuletzt geprüft?“.
- **Optionen:** komplette OSV-Datenbank lokal spiegeln (npm allein mehrere hundert MB) ·
  bei jedem Intervall blind alle Projekte neu abfragen · nur die Änderungsliste von OSV verfolgen
  und gezielt nachprüfen
- **Entscheidung:**
  - **Abgleich:** Solange die Wache an ist, lädt DEVwerft stündlich je genutztem Ökosystem den
    Anfang von `modified_id.csv` aus dem öffentlichen OSV-Bucket (HTTP-Range, ab 64 KB, höchstens
    4 MB), bis die zuletzt bekannte Zeit erreicht ist. Der erste Abgleich merkt nur den Stand.
    Es geht dabei nichts über die Projekte hinaus, nicht einmal Paketnamen.
  - **Prüfung:** Jedes bewachte Projekt wird spätestens nach dem gewählten Abstand (6, 12, 24
    Stunden oder wöchentlich) geprüft, und sofort, wenn der Abgleich neue Meldungen für eines
    seiner Ökosysteme bringt. Die Prüfung selbst ist der bekannte Scan (OSV-Abfrage mit
    Paketnamen und Versionen, lokale Suche nach Zugangsdaten).
  - **Nachweis:** Jede Prüfung speichert den Datenbank-Stand je Ökosystem, die Zahl geprüfter
    Pakete und wie viele Meldungen seit der vorigen Prüfung neu waren. Die letzten 200 neuen
    Meldungen bleiben für die Anzeige. Ablage: `security-watch.json` im Konfigordner der App,
    je Projekt die letzten zehn Prüfungen.
  - **Benachrichtigung** nur bei Schwachstellen oder Zugangsdaten, die bei der vorigen Prüfung
    noch nicht da waren.
- **Folgen:** Kein großer lokaler Spiegel, trotzdem werden neue Lücken binnen etwa einer Stunde
  bemerkt. Die Wache ist aus, bis man sie einschaltet, weil sie Paketnamen an osv.dev schickt.
  Pausieren des Autopiloten hält auch die Wache an.
