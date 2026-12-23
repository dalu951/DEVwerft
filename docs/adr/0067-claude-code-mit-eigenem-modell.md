# ADR-0067: Claude Code mit eigenem Modell führt Befehle hinter der Abschottung aus

- **Status:** angenommen (2026-12-23), ergänzt ADR-0008, ADR-0014 und ADR-0043
- **Kontext:** In „Selbstständig“ startet die App Claude Code im Auto-Modus. Dort prüft der Server von
  Anthropic jeden Befehl, bevor er läuft. Mit einem fremden Modell gibt es diese Prüfung nicht, und seit
  2.1.337 lehnt Claude Code dann ab, statt selbst zu prüfen
  ([Anthropic](https://code.claude.com/docs/en/auto-mode-classifier-billing)). Nachgestellt mit 2.1.357
  und nachgebautem Modell:

  | Schritt im Projekt | Auto-Modus | jetzt |
  |---|---|---|
  | Dateien schreiben, `ls`, `git status`, `mkdir`, `rm` | läuft | läuft |
  | `npm install`, `npm test`, Build, `node`, `curl` | fällt weg | läuft |
  | `git add`, `git commit`, `git checkout -b` | fällt weg | läuft |
  | Schreiben neben dem Projekt | fällt weg | abgelehnt |
  | Ergebnis des Laufs | gescheitert | Erfolg |

  Der Probelauf mit Glimmer schaffte 8 von 9 Aufgaben, weil „Mein Produkt“ nur „Nur lesen“ und
  „Vorsichtig“ nutzt.
- **Entscheidung:**
  - **`acceptEdits` mit freigegebenen Befehlen** (`--allowedTools=Bash,WebFetch`) statt des Auto-Modus,
    sobald Claude Code ein fremdes Modell nutzt. Dateien prüft Claude Code dabei weiter selbst: nur im
    Projekt, keine Einstellungen. `bypassPermissions` schaltet auch das ab und ist deshalb verworfen.
    MCP-Werkzeuge bleiben ohne eigene Erlaubnis gesperrt: Sie wirken außerhalb der Abschottung.
  - **Nur mit voller Abschottung** (Linux mit bubblewrap). Der Start selbst verlangt sie
    (`Job::fenced`): Ohne sie startet kein Lauf mit freien Befehlen.
  - **Engere Grenzen als sonst.** Freie Befehle kämen an die eigenen Ordner von Claude Code, und dort
    liegt manches, was andere Sitzungen ausführen: Skills, Plugins, Hook-Skripte, `shell-snapshots`.
    Beschreibbar ist deshalb nur der Verlauf dieses Projekts. Laufdaten landen in leeren Ordnern, die
    mit dem Lauf verschwinden, der Rest ist schreibgeschützt. Die Anmeldung bei Anthropic ist
    verborgen, das eigene Modell braucht sie nicht. `tests/fence.rs` prüft jede dieser Grenzen.
  - **Sonst gilt „Vorsichtig“, und das steht vorher da.** Bei Landlock, unter macOS und Windows und bei
    ausgeschaltetem Schutz zeigt die Oberfläche unter „Freiheit“, dass und warum keine Befehle laufen.
    Mit „Rückfragen an mich“ fragt Claude Code vor jedem Befehl. Der Ablauf und der CI-Wächter sagen
    dem Agenten dann, dass DEVwerft die Prüfungen übernimmt (`effective_autonomy`).
  - **Claude-Modelle hinter einem fremden Zugang** behalten den Auto-Modus, denn der Zugang kann die
    Prüfung durchreichen. Tut er es nicht, nennt das Ergebnis jetzt den Grund.
- **Warum nicht überall:** Landlock kann innerhalb erlaubter Ordner nichts wieder sperren. Ein Befehl
  könnte dort Git-Hooks oder die Einstellungen von Claude Code ändern, die später ungeschützt laufen.
  Unter macOS fehlen die leeren Ordner, und die Regeln sind auf keinem Mac nachgewiesen. Windows
  schottet Ordner nicht ab.
- **Folgen und Grenzen:**
  - Das Netz bleibt offen wie in ADR-0043. Ein Befehl kann Inhalte des Projekts verschicken.
  - Die Lernschleife (ADR-0021) darf weiter in ihren Ordner schreiben.
  - Messwerte und Sitzungsnotizen, die ECC-Hooks in `~/.claude` ablegen, gehen nach solchen Läufen
    verloren.
  - Bei Projektpfaden über 200 Zeichen kürzt Claude Code den Namen des Verlaufs selbst. Dort gilt
    „Vorsichtig“.
  - Ein Zugang, der für fremde Modelle eigene Prüfergebnisse liefert (LiteLLM kann das), wird nicht
    erkannt. Es gilt trotzdem der Weg über die Abschottung.
  - Neue Ordner, die Claude Code in `~/.claude` anlegen will, sind gesperrt, bis sie in
    `CLAUDE_SCRATCH` stehen.
