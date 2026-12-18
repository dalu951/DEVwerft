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
