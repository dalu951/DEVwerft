# ADR-0030: Implementierungsforschung vor dem Feature-Ablauf

- **Status:** angenommen (2026-12-19)
- **Kontext:** Nutzer nennen nur ein Feature. Bisher ging der geführte Ablauf (ADR-0012) direkt
  ins Planen. Welche Bibliotheken schon da sind, welche Skills und Fachleute helfen und ob das
  Feature für einen Durchlauf zu groß ist, musste der Agent nebenbei erraten. Devwerft soll das
  selbst entscheiden und nachprüfen, bevor Code entsteht (ECC: Search-First, Plan vor Code).
- **Entscheidung:**
  - Neues Modul `devwerft_core::research` mit vier Schritten: **Bestand aufnehmen** (Ökosysteme
    und direkte Abhängigkeiten aus Cargo.toml, package.json, go.mod, requirements.txt,
    pyproject.toml; Doku-Titel aus README, AGENTS.md, `docs/`; installierte und verfügbare
    Skills über `ecc-universal`), **Wissen abfragen** (Ludmanager, siehe unten), **Code und
    Doku erkunden** (der Agent arbeitet nur lesend und liefert einen JSON-Bericht; bei
    unlesbarem Format eine zweite Runde nur für das Format) und **Entscheiden**.
  - Devwerft prüft den Bericht gegen den Bestand: nicht vorhandene Dateien fallen weg,
    Bibliotheken werden als „vorhanden“ oder „neu“ markiert, Skills als aktiv, fehlend oder nicht
    verfügbar. Fehlende Skills aus dem Katalog installiert Devwerft selbst (ADR-0007).
    Abhängigkeiten zwischen Teilaufgaben, die ins Leere oder rückwärts zeigen, werden entfernt.
  - **Route:** Bis drei Teilaufgaben und `scope: small` baut der geführte Ablauf direkt. Sonst
    plant Devwerft eine neue Phase mit den Teilaufgaben als Änderungsliste in die Roadmap ein
    (ADR-0013; ohne Roadmap wird eine angelegt), committet nur die Roadmap und baut die Aufgaben
    nacheinander automatisch ab. Jede Aufgabe läuft durch alle sieben Schritte mit eigener Prüfung.
  - Das Ergebnis geht als `FlowRequest.research` in jeden Schritt des Ablaufs mit. Die erste
    Zeile des Ziels bleibt unverändert, Branch und Commit-Titel ändern sich nicht.
  - **Ludmanager:** Der MCP-Server des Ludmanagers ist standardmäßig vorbelegt
    (`https://ludmanager.de/api/proxy/mcp`, beim Bauen über `DEVWERFT_LUDMANAGER_URL` änderbar)
    und **nur mit Abo nutzbar**. Ohne Schlüssel ist er gesperrt. Beim Eintragen prüft Devwerft
    Schlüssel und Abo mit `initialize` und `tools/list` (401 = Schlüssel ungültig, 402/403 = kein
    aktives Abo) und speichert den Schlüssel nur bei aktivem Abo, im Schlüsselbund unter
    demselben Eintrag wie die MCP-Verwaltung (`mcp:DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION`). Devwerft
    fragt `suche_wissen` selbst ab, unabhängig vom Agenten, und gibt nur die Ausschnitte als
    Hintergrund weiter. Fehler beim Wissen halten die Forschung nicht an.
  - Oberfläche: „Feature bauen“ hat den Schalter „Erst erforschen“ (Standard an) und die Karte
    „Wissen aus dem Ludmanager“. Fachleute erscheinen in Alltagssprache, keine ECC-Begriffe.
- **Folgen:** Der Plan baut auf geprüften Fakten auf, große Features landen nachvollziehbar in
  der Roadmap. Die Forschung kostet einen zusätzlichen, nur lesenden Agentenlauf; wer das nicht
  will, schaltet sie ab. Nachfolgende Roadmap-Aufgaben bauen aufeinander auf (jede startet vom
  Branch der vorigen).
