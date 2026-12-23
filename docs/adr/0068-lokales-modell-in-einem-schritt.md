# ADR-0068: Lokales Modell in einem Schritt einrichten

- **Status:** angenommen (2026-12-23), ergänzt ADR-0014 und ADR-0057
- **Kontext:** Ein Modell auf dem eigenen Rechner braucht bisher Vorwissen: Laufzeit wählen, passendes
  Modell finden, Kontext umstellen, Adresse eintragen. Wer das falsche nimmt, lädt 20 GB umsonst.
  Ollama stellt unter 24 GiB Grafikspeicher nur 4.000 Tokens Kontext ein
  ([Ollama](https://docs.ollama.com/context-length)), damit arbeitet kein Agent.
- **Entscheidung:**
  - **Ollama als Laufzeit.** Es läuft auf allen drei Systemen, spricht die APIs von OpenAI und
    Anthropic (also auch mit Claude Code), setzt abgebrochene Downloads fort und prüft jeden Teil
    gegen seine SHA-256-Summe. llama.cpp wäre kleiner, dann müsste DEVwerft aber Download,
    Grafikbibliotheken und Modellwechsel selbst pflegen.
  - **Vorhandenes zuerst.** Antwortet auf dem üblichen Anschluss ein Ollama, das das Modell hat oder
    neu genug ist, wird es genutzt. Sonst lädt DEVwerft nach Zustimmung eine feste Fassung von GitHub
    (Prüfsumme im Quellcode) in den eigenen Ordner, ohne Administratorrechte. Laufende Server von
    LM Studio und llama.cpp bietet die App zum Eintragen an.
  - **Die eigene Laufzeit** antwortet nur auf `127.0.0.1:21434`, kennt keine Cloud-Modelle, legt keine
    Gespräche auf der Festplatte ab, bekommt keine Zugangsdaten aus der Umgebung und endet mit der
    App. Bleibt sie nach einem Absturz übrig, beendet der nächste Start sie. Jeder Agentenstart mit
    einem solchen Profil weckt sie.
  - **Kontext am Modell.** DEVwerft legt in Ollama eine Fassung mit festem `num_ctx` an (65.536, bei
    genug Speicher 131.072). Sie teilt sich die Daten mit dem Original. Einstellungen des Nutzers
    bleiben, wie sie sind.
  - **Erst rechnen, dann laden.** Bedarf = Modell + Kontext + 1,5 GB. Der Speicher für den Kontext
    folgt aus dem Aufbau des Modells (Kopfdaten der GGUF-Dateien).

    | Urteil | Bedingung | Folge |
    |---|---|---|
    | Passt | ganz im Grafikspeicher | wird empfohlen |
    | Sehr langsam | nur mit Arbeitsspeicher | nur nach ausdrücklichem Haken |
    | Zu groß | passt nirgends | nicht wählbar |

    Der Kern rechnet beim Start selbst nach, prüft den freien Platz (mit 5 GB Reserve) und fragt das
    Verzeichnis nach der aktuellen Größe. Ist sie mehr als 10 % über der angezeigten, lädt er nichts.
  - **Eine kurze, gepflegte Liste** statt einer Suche (Stand 23.12.2026). Alle stehen unter Apache 2.0:

    | Modell | Download | ab Grafikspeicher | Grund |
    |---|---|---|---|
    | [Qwen4 35B](https://ollama.com/library/qwen4) | 37 GB | 48 GB | stärkstes laut Hersteller, schnell, weil je Token nur ein Teil rechnet |
    | [Qwen3.8 27B](https://ollama.com/library/qwen3.8) | 18 GB | 24 GB | gute Werte beim Programmieren |
    | [gpt-oss 20B](https://ollama.com/library/gpt-oss) | 14 GB | 16 GB | bestes für diese Größe |
    | [Gemma 4 12B](https://ollama.com/library/gemma4) | 7 GB | 12 GB | kleinstes, das noch vertretbar ist |
    | [Muse Glimmer 1.5](https://ollama.com/library/muse-glimmer-1.5) | 19 GB | 24 GB | siehe unten |

    Muse Glimmer 1.5 wird nie zuerst empfohlen: Im Probelauf löste es 8 von 9 Aufgaben, aber 18 % der
    Werkzeugaufrufe hatten falsche Namen. Es bringt außerdem eigene Nutzungsregeln von Meta mit, die
    die App verlinkt.
  - **Die Probe entscheidet.** Nach dem Laden läuft die Prüfung aus ADR-0057. Fällt das Modell durch,
    bleibt das Profil, der Agent behält aber seine bisherige Einstellung.
- **Folgen und Grenzen:**
  - Die eigene Laufzeit kostet bis zu 1,8 GB Download, weil die Bibliotheken für Nvidia dabei sind.
  - Karten von AMD laufen in der eigenen Laufzeit über Vulkan, nicht über ROCm.
  - Erkannt werden Nvidia (`nvidia-smi`), AMD unter Linux, alle Karten mit eigenem Speicher unter
    Windows und Apple-Chips. Intel-Karten unter Linux und gemeinsam genutzter Speicher bei
    AMD-Prozessoren werden nicht erkannt; die App rät dort eher zu Unrecht ab.
  - Der Bedarf ist gerechnet, nicht gemessen. Belegen andere Programme viel Grafikspeicher, wird es
    langsamer; das zeigt die Probe beim Tempo.
  - Etiketten bei Ollama können auf eine neue Fassung zeigen. Die Größe wird geprüft, der Inhalt nur
    gegen die Prüfsummen des Verzeichnisses.
  - Neue Fassungen von Ollama und neue Modelle kommen mit Updates von DEVwerft. Beim Anheben: Fassung,
    Prüfsummen und Größen in `models/local/engine.rs`, Modelle in `models/local/catalog.rs`.
