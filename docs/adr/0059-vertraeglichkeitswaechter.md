# ADR-0059: Verträglichkeit mit Agentenversionen überwachen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0017
- **Kontext:** Die App steuert sechs fremde Programme über deren Startoptionen und Ausgabeformate.
  Die erscheinen fast täglich neu, viele Nutzer bekommen das Update von selbst. Unsere Tests liefen nur
  gegen Mitschnitte. Codex lehnte deshalb unbemerkt unsere Optionen für „Selbstständig“ ab (PR 113).
- **Entscheidung:**
  - **Echte Agenten, nachgebautes Modell:** `examples/agentenwaechter.rs` startet einen Agenten über
    denselben Weg wie die App. Das Modell läuft auf dem eigenen Rechner, spricht die API jedes
    Agenten und stellt feste Schritte. Es braucht keine Anmeldung und kostet nichts.
  - **Geprüft wird, worauf sich die App verlässt**, je Freiheitsstufe, mit und ohne Abschottung
    (ADR-0043):

    | Bereich | Bestanden, wenn |
    |---|---|
    | Start | der Agent unsere Optionen annimmt und fertig wird |
    | Ausgabe | Antwort, Arbeitsschritt, Sitzungs-ID, Ergebnis und Verbrauch ankommen |
    | Freiheit | erlaubte Schritte wirken und verbotene nicht, auch neben dem Projekt |
    | Nachfrage | eine fortgesetzte Sitzung die vorige kennt |
    | Anmeldung | eine Ablehnung als Fehler mit Grund ankommt |
    | Claude Code | Rückfragen live gehen (ADR-0026), Zwischenrufe ankommen (ADR-0070) und MCP-Server sich eintragen lassen |

  - **Spannen im Repo:** `harness/checked-versions.json` nennt je npm-Paket die älteste und neueste
    geprüfte Version. Die App zeigt danach „geprüft“ oder „ungeprüft“. Sie fragt dafür nichts im Netz
    ab, neue Spannen kommen mit App-Updates.
  - **Kein Zwang:** Ein ungeprüfter Agent startet wie jeder andere. Fast jede neue Version
    funktioniert, und eine Sperre träfe jeden, der seine Agenten aktuell hält.
  - **Täglicher Lauf** (`agent-watch.yml`) mit den neuesten Versionen. Bricht einer in zwei Anläufen,
    schlägt der Lauf fehl, und je Agent entsteht ein Issue mit Version und Grund. Es schließt sich,
    sobald der Agent wieder besteht.
  - **Pull Requests** an der Anbindung prüfen stattdessen beide Enden jeder Spanne. So ist „geprüft“
    belegt, und eine fremde Neuerung hält keinen Pull Request auf.
  - **Fremder Code bleibt für sich:** Der Job mit den Agenten hat nur Leserecht, keine Secrets und
    keinen Cache. Die Issues schreibt ein eigener Job aus dem Ergebnis.
- **Verworfen:** Spannen automatisch auf main erweitern. Der Job bräuchte Schreibrecht am Code, und auf
  Pull Requests von GitHub Actions läuft unsere CI nicht von selbst. Erweitert wird vor jedem Release
  ([release.md](../release.md)).
- **Nebenfunde:**
  - Qwen Code nennt den Grund eines Fehlers in einem Feld, das die App nicht las. Behoben.
  - Claude Code 2.1.357 lässt in „Selbstständig“ mit eigenem Modell Schritte weg, die seine
    Sicherheitsprüfung bräuchten, und meldet den Lauf als gescheitert. Diese Prüfung gibt es nur bei
    Anthropic. Behoben in [ADR-0067](0067-claude-code-mit-eigenem-modell.md), der Wächter prüft den Fall mit.
  - Unter Ubuntu ab 24.04 mit bubblewrap konnte Codex abgeschottet nichts schreiben, weil sich seine
    Sandbox dort nicht verschachteln lässt. Behoben (Nachtrag in ADR-0043).
  - Qwen Code schreibt in „Vorsichtig“ auch neben das Projekt. Dort schützt nur die Abschottung.
- **Folgen und Grenzen:**
  - Geprüft wird nur unter Linux. Brüche, die es nur unter Windows oder macOS gibt, bleiben unbemerkt.
  - Innerhalb einer Spanne sind Stichproben gelaufen, nicht jede Version.
  - Das nachgebaute Modell zeigt nicht, ob ein Anbieter seine Anmeldung oder sein Modell ändert.
    Gemini CLI läuft mit Schlüssel statt mit der Anmeldung, die Nutzer haben.
  - Die Einrichtung über ECC gehört nicht dazu, nur die Befehle, die die App selbst aufruft.
