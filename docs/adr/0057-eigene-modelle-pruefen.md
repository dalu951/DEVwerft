# ADR-0057: Eigene Modelle vor dem Einsatz prüfen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0014
- **Kontext:** Der Verbindungstest fragt nur die Modellliste ab. Ob Agenten mit dem Modell arbeiten
  können, zeigte sich erst im Lauf, und oft gar nicht als Fehler:
  - Ollama stellt unter 24 GiB Grafikspeicher nur 4.000 Tokens Kontext ein, empfiehlt für Agenten
    aber mindestens 64.000 ([Ollama](https://docs.ollama.com/context-length)). Zu lange Texte kürzt
    es über die OpenAI-API still.
  - Agenten nehmen für ein unbekanntes Modell eigene Werte an und fassen deshalb zu spät zusammen.
  - Im Probelauf mit Muse Glimmer hatten 59 von 238 Werkzeugaufrufen einen verdoppelten Namen
    („Read.Read“). Einzelne Testaufrufe waren vorher gelungen.
- **Entscheidung:**
  - **Vier Proben auf Wunsch** (`models/check`), über dieselbe API wie der Agent und mit festem
    Beispieltext:

    | Probe | Bestanden, wenn |
    |---|---|
    | Streaming | die Antwort in Teilen ankommt, nicht erst am Ende |
    | Werkzeuge | mindestens sechs Aufrufe in einer Unterhaltung Namen und Angaben treffen |
    | Kontext | das Modell zwei Zahlen vom Anfang und aus der Mitte eines Textes mit 64.000 Tokens nennt |
    | Tempo | 8 Tokens je Sekunde und das erste Zeichen nach höchstens 3 Minuten |

  - **Der Nachweis zählt, nicht die Auskunft.** Was Ollama, llama.cpp, LM Studio und vLLM über ihren
    Kontext sagen, bestimmt nur den ersten Versuch und den Hinweis. Reicht der Kontext nicht, sucht
    die Probe abwärts bis 4.000.
  - **Drei Stufen:** ab 64.000 gut, ab 32.000 mit Einschränkungen, darunter ungeeignet. Dazu
    nennt die Oberfläche den nächsten Schritt, passend zum Server.
  - **Werte je Agent:** Kontext, Ausgabelimit (ein Viertel, höchstens 32.000) und Zeitlimit (das
    Dreifache der Wartezeit bei vollem Kontext, 10 bis 30 Minuten) gehen beim Start mit.

    | Agent | Weg |
    |---|---|
    | Claude Code | `CLAUDE_CODE_MAX_CONTEXT_TOKENS`, `CLAUDE_CODE_MAX_OUTPUT_TOKENS`, `API_TIMEOUT_MS`, `CLAUDE_STREAM_IDLE_TIMEOUT_MS` |
    | Codex | `model_context_window`, `stream_idle_timeout_ms` |
    | Kimi Code | `KIMI_MODEL_MAX_CONTEXT_SIZE`, `KIMI_CODE_LLM_HEADERS_TIMEOUT_MS` |
    | OpenCode | `limit`, `headerTimeout`, `chunkTimeout` |
    | Qwen Code | `QWEN_CODE_API_TIMEOUT_MS`, `QWEN_CODE_MAX_OUTPUT_TOKENS`, Kontext über eine Vorgabendatei je Lauf (`QWEN_CODE_SYSTEM_DEFAULTS_PATH`) |

    Kimi Code hält oberhalb von 50.000 Tokens immer 50.000 frei und fasste bei 64.000 nach jeder
    gelesenen Datei zusammen. Zwischen 50.000 und 92.500 bekommt es deshalb 50.000.
  - **Anhalten trennt die Verbindung**, auch mitten im Warten, damit der Server nicht weiterrechnet.
  - **Kein Zwang:** Ein ungeprüftes oder durchgefallenes Modell lässt sich weiter benutzen. Das
    Ergebnis steht am Profil und verfällt, wenn sich Adresse, API oder Modell ändern.
- **Nachweis:** Mit echtem Claude Code 2.1.357, Codex 0.180.0, OpenCode 1.19.6, Qwen Code 0.31.0 und
  Kimi Code 2.9.1 gegen ein nachgestelltes Modell: Mit den Werten fasst jeder rechtzeitig zusammen,
  ohne sie keiner.
- **Folgen und Grenzen:**
  - Die Probe braucht je nach Server 70.000 bis 200.000 Tokens. Bei einem Abo zählen sie mit.
  - Fehler, die nur ab und zu auftreten, kann sie übersehen. Bei jedem vierten falschen Aufruf
    entgeht ihr etwa jeder sechste Fall.
  - Ein Modell, das die Zahlen gelesen hat, aber nicht wiedergibt, gilt als zu klein.
  - Mehr als 200.000 Tokens stellt die App nie ein, auch wenn der Server mehr nennt.
  - Codex spricht die Responses-API, geprüft wird die Chat-API desselben Servers.
  - Stellt jemand den Server um, merkt die App das erst bei der nächsten Probe.
  - Eigene Einstellungen in Qwen Code (`contextWindowSize`) gehen den Vorgaben vor. Eine Vorgabendatei
    des Administrators gilt in solchen Läufen nicht, außer sie ist über die Variable gesetzt.
