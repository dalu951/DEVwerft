# ADR-0048: OpenCode 1 und 2 sicher anbinden

- **Status:** angenommen (2026-12-23), ergänzt ADR-0017 und ADR-0043
- **Kontext:** OpenCode 1 (`opencode-ai`) und 2 (`@opencode/cli`) heißen beide `opencode` und lesen
  dieselben Einstellungen, setzen Rechte aber verschieden um. Mit echten Versionen (1.19.6 und
  2.6.7) und einem nachgestellten Modell zeigte sich, ohne die Abschottung aus ADR-0043:

  | Weg | Version 1 | Version 2 |
  |---|---|---|
  | „Vorsichtig“ schreibt in fremde Ordner | abgelehnt | **möglich** |
  | Verweis im Projekt führt nach draußen | **möglich** | **möglich** |
  | `opencode.json` im Projekt erlaubt dem Agenten mehr | **möglich** | **möglich** |
  | Ein laufender Dienst des Nutzers übernimmt den Auftrag | gibt es nicht | **möglich** |
  | Hält den Startordner der App für das Projekt (`PWD`) | **möglich** | nein |

  Beim gemeinsamen Dienst galten weder unsere Rechte noch das gewählte Modell: Der Auftrag ging an
  ein Modell im Netz, obwohl ein eigenes eingestellt war. Der Dienst läuft zudem außerhalb der
  Abschottung.
- **Entscheidung:**
  - **Version vor jedem Start abfragen** (`harness/opencode.rs`, aufgerufen in `start_command`).
    Nur eine sicher erkannte Version 1 gilt als solche. Alles andere gilt als Version 2: Eine
    verkannte Version 1 bricht an `--standalone` ab, statt ungeschützt zu laufen.
  - **Eigener Dienst je Lauf** (`--standalone`) bei Version 2, in jeder Freiheitsstufe. Zugangsdaten
    des gemeinsamen Dienstes sieht der Agent in der Abschottung nicht.
  - **Sperren, die kein Projekt aufhebt,** in „Nur lesen“ und „Vorsichtig“: fremde Ordner, Befehle
    und je nach Stufe Bearbeiten.
    - Version 2: `policies` in einer Datei je Lauf über `OPENCODE_CONFIG`. Über
      `OPENCODE_CONFIG_CONTENT` hätte das Projekt Vorrang.
    - Version 1 kennt keine Richtlinien. Jeder Agent aus `opencode debug config` bekommt die Regeln
      als letzte, unter Namen wie `bash**`, die auf `bash` passen und noch nicht vorkommen.
      Lässt sich die Liste nicht lesen, startet er keine Unteragenten.
  - **Verweise:** Führt einer aus dem Repository hinaus, sind in „Vorsichtig“ alle Verweise fürs
    Bearbeiten gesperrt, denn auch einer nach innen kann über ihn hinausführen.
    Passen die Sperren bei Version 1 nicht in die Umgebung, gelten sie gröber: erst für ganze
    Ordner, notfalls für jedes Bearbeiten.
  - **In „Vorsichtig“ nie zu ändern:** `.git`, `.opencode`, `opencode.json` und `node_modules`. Dort
    entstünde Code, der später ohne Rückfrage läuft.
- **Nachweis:** `examples/opencode_grenzen.rs` versucht es mit einem echten OpenCode auf 17 Wegen,
  auch über Unteragenten und mit einem feindlichen Projekt. Nach jedem Versionssprung von OpenCode
  neu ausführen. Beide Versionen hielten dicht, ohne Abschottung, mit bubblewrap und mit Landlock.
- **Folgen und Grenzen:**
  - Der Start dauert mit Version 2 rund 0,2 Sekunden länger, mit Version 1 rund 1,5 Sekunden.
  - Ordner, die jemand in der Abschottung zusätzlich erlaubt, erreicht OpenCode nur in
    „Selbstständig“.
  - Setzt jemand selbst `OPENCODE_CONFIG`, gilt diese Datei mit Version 2 in „Nur lesen“ und
    „Vorsichtig“ nicht. Richtlinien in den eigenen, benutzerweiten Einstellungen gehen unseren vor.
  - Plugins und MCP-Server, die ein Projekt mitbringt, sind Programme und halten sich an keine
    dieser Regeln. Davor schützt nur die Abschottung, unter Windows also bisher nichts.
  - Unter Windows sind die Regeln nur mit Tests geprüft, nicht mit einem echten OpenCode.
