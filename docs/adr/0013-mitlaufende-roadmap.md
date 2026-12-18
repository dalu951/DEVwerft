# ADR-0013: Mitlaufende Roadmap im Repository mit kleiner Aufgaben-Schnittstelle

- **Status:** angenommen (2026-12-18)
- **Kontext:** Devwerft soll für jedes Projekt aus Zielen und Zeiten eine realistische, detaillierte
  Roadmap planen, die mitläuft: Fortschritt aus Git und PRs erkennt, Termine nachzieht und die
  nächsten Arbeitsschritte selbst plant und prüft. Der geführte Ablauf führt Aufgaben aus und
  braucht dafür eine stabile Quelle, ohne das Innenleben der Roadmap zu kennen.
- **Entscheidung:**
  - **Ablage:** Die Roadmap liegt im Repository unter `.devwerft/roadmap.json` (Schema-Version im
    Feld `schema`). Sie wird mit dem Code versioniert, bleibt beim Nutzer und braucht keinen Server.
    Geschrieben wird nur nach erfolgreicher Prüfung (eindeutige IDs, bekannte Meilensteine,
    keine Kreise in den Abhängigkeiten, Schätzungen über 0) und atomar.
  - **Modell nach einer bewährten Kunden-Roadmap:** Kopf (Titel, Untertitel, Stand, Annahmen), Ziele mit
    Terminen, Kapazität (Stunden pro Woche, Arbeitstage, Puffer) und Pausen, Bahnen
    (Arbeitsstränge), Stufen (Go-Lives), Phasen mit Ziel, Lieferumfang, „Fertig, wenn“,
    Abhängigkeiten und Hinweisen, Meilensteine (Prüfpunkte und Go-Lives), offene Fragen und
    Entscheidungen, Risiken (Wahrscheinlichkeit, Auswirkung, Gegenmaßnahme), Anforderungskatalog
    mit Zuordnung zu Stufen, Leitlinien und Quellen. Zusätzlich hat jede Phase **Aufgaben** mit
    Abnahmekriterien, Schätzung in Stunden, Abhängigkeiten, Priorität, Status und Belegen. Die
    Aufgaben machen die Roadmap ausführbar und nachverfolgbar.
  - **Schnittstelle zum geführten Ablauf** (`devwerft_core::roadmap`, als Tauri-Befehle mit
    Präfix `roadmap_`):
    - `next_tasks(&Roadmap, limit) -> Vec<NextTask>`: begonnene Aufgaben zuerst, danach offene
      Aufgaben mit erledigten Abhängigkeiten, sortiert nach Meilenstein, Priorität, Planreihenfolge.
      `NextTask` enthält Titel, Beschreibung, Abnahmekriterien, Branch und einen fertigen
      Arbeitsauftrag (`brief`) ohne ECC-Begriffe.
    - `task_started(id, branch)`, `task_finished(id, Evidence)`, `task_blocked(id, reason)`:
      Rückmeldungen des Ablaufs. Ein Start vor erledigten Abhängigkeiten wird abgelehnt.
    - Diese Funktionen bleiben stabil. Planung, Terminrechnung und Abgleich ändern sich dahinter,
      ohne dass der geführte Ablauf angepasst werden muss.
  - **Konventionen für den Abgleich:** Branches heißen `roadmap/<id>-<kurztitel>`, Commits tragen
    die Zeile `Roadmap-Task: <id>`. Daran erkennt der spätere Abgleich mit Git und den Git-Diensten,
    zu welcher Aufgabe Arbeit gehört.
  - **Planung:** Den Inhalt (Meilensteine, Aufgaben, Schätzungen) entwirft das gewählte Harness im
    Hintergrund nach der ECC-Planungsweise. Devwerft prüft den Entwurf, rechnet Termine
    deterministisch aus der Kapazität und meldet, wenn Ziele im Zeitrahmen nicht erreichbar sind.
- **Folgen:** Wer die Datei von Hand bearbeitet, bekommt beim Laden eine klare Fehlermeldung statt
  eines stillen Fehlers. Neue Felder müssen Standardwerte haben, sonst steigt die Schema-Version.
  Daten bleiben lokal, es gibt keine Telemetrie.

## Nachtrag (2026-12-18): Planen, Mitlaufen und interaktives Einplanen

- **Quelle der Wahrheit:** Die Roadmap ist der Plan des Projekts. Oben stehen wenige feste Ziele,
  darunter Stufen, Phasen und beliebig tief verschachtelte Aufgaben (`parent`). Eine Aufgabe mit
  Teilaufgaben ist ein Container: Geplant, gerechnet und ausgeführt werden nur die Blätter, Status
  und Stunden des Containers ergeben sich aus ihnen. Abhängigkeiten auf einen Container gelten für
  alle seine Blätter, Teilaufgaben erben die Abhängigkeiten ihrer Eltern.
- **Terminrechnung (`schedule`):** eine Person arbeitet nacheinander. Stunden pro Tag = Stunden pro
  Woche / Arbeitstage, jede Schätzung bekommt den Puffer. Pausen und freie Tage werden
  übersprungen, erledigte Aufgaben behalten ihre echten Daten. Phasen beginnen nach ihren
  Abhängigkeiten. Je Stufe gibt es eine Prognose mit Reserve und Zustand (im Plan, knapp, zu spät).
  `apply` schreibt Phasen- und Meilensteintermine zurück und vermerkt Verschiebungen im Verlauf.
- **Mitlaufen (`track`, `refresh`):** Der Abgleich liest Commits mit `Roadmap-Task:` auf dem
  Hauptbranch, `roadmap/`-Branches und offene PRs und setzt Aufgaben auf „in Arbeit“ bzw.
  „erledigt“ (mit Beleg). Die laufende Prüfung (`check`) meldet zu späte oder knappe Stufen,
  Blockaden, stockende Aufgaben, überfällige Fragen, Erledigtes ohne Beleg und Phasen ohne Aufgaben.
- **Planen (`plan`):** Aus Zielen, Start, Frist, Kapazität und Pausen entsteht ein Auftrag an das
  Harness. Es schreibt `.devwerft/roadmap-entwurf.json`; Devwerft übernimmt die Vorgaben des
  Nutzers unverändert, behält bisherigen Fortschritt und rechnet. Die Vorgaben liegen solange in
  `.devwerft/roadmap-entwurf-vorgaben.json`, damit ein offener Entwurf einen Neustart übersteht.
- **Integrierend einplanen (`edit`):** Jede Änderung, ob vom Nutzer in der Ansicht oder vom Agenten,
  ist eine Liste kleiner Operationen (`Change`), die geprüft und atomar angewendet wird. Ändert der
  Nutzer Inhalte (auch Ziele oben), entsteht ein Auftrag (`ripple_brief`) für die betroffenen
  Phasen davor und danach. Das Harness antwortet mit einer Änderungsliste in
  `.devwerft/roadmap-aenderungen.json` statt einem neuen Plan. Der Agent darf Ziele, Stufentermine
  und Erledigtes nicht ändern. Wird eine Liste abgelehnt, bekommt das Harness die Begründung und
  bessert einmal nach, damit der autonome Betrieb weiterläuft.
- **Rückgängig:** Vor jeder gespeicherten Änderung wird der Stand unter `.devwerft/versionen/`
  abgelegt (die letzten 30).
