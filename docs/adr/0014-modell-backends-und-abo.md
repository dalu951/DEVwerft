# ADR-0014: Modell-Backends und Abo-Zugang

- **Status:** angenommen (2026-12-18)
- **Kontext:** Devwerft steuert Harness-CLIs (ADR-0002). Wer eigene Modelle betreibt oder den
  DEVwerft-Abo-Zugang nutzt, soll sie ohne Handarbeit in jeder Sitzung verwenden können.
  Eingaben und Antworten dürfen nirgends gespeichert werden.
- **Entscheidung:**
  - Ein **Modell-Profil** besteht aus Name, API-Art (OpenAI- oder Anthropic-kompatibel),
    Basisadresse und Modell. Die Profile liegen in `models.json` im App-Ordner, der
    Zugangsschlüssel nur im Schlüsselbund (`model-key:<id>`).
  - Je Harness wird ein Profil gewählt oder die eigene Anmeldung des Harness genutzt.
    Claude Code braucht Anthropic-kompatible Endpunkte (`ANTHROPIC_BASE_URL`,
    `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_MODEL` und die Alias-Modelle), Qwen Code
    OpenAI-kompatible (`OPENAI_BASE_URL`, `OPENAI_API_KEY`, `OPENAI_MODEL`).
  - Die Werte gehen beim Sitzungsstart als Umgebungsvariablen an den Kindprozess, nie als
    Argumente. Konkurrierende Variablen (z. B. `ANTHROPIC_API_KEY`, `QWEN_MODEL`) werden entfernt.
  - Mit eigenem Backend wird Telemetrie der Harnesses abgeschaltet
    (`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, `GEMINI_TELEMETRY_ENABLED=false`).
  - HTTPS ist Pflicht. `http://` nur für den eigenen Rechner und private Netze.
  - Der Verbindungstest fragt nur die Modellliste ab. Abo-Server können zusätzlich
    `GET …/devwerft/usage` anbieten (siehe `docs/abo-gateway.md`), dann zeigt Devwerft den Verbrauch.
  - Die Abo-Adresse kann beim Bauen über `VITE_DEVWERFT_ABO_URL` vorbelegt werden. Im Code
    steht keine feste Adresse.
  - **Nachtrag 23.12.2026:** Das Abo ist ausgeblendet, bis die rechtlichen Fragen geklärt sind.
    Die Auswahl „DEVwerft-Abo“ erscheint nur, wenn diese Variable beim Bauen gesetzt ist, oder
    beim Bearbeiten eines vorhandenen Abo-Profils. Solche Profile funktionieren weiter.
- **Folgen:** Jeder kompatible Server funktioniert (vLLM, llama.cpp, Ollama, LM Studio, LiteLLM,
  eigene Gateways). Der Abo-Server selbst ist nicht Teil dieses Repos. Qwen Codes
  Nutzungsstatistik lässt sich nur in `~/.qwen/settings.json` abschalten
  (`privacy.usageStatisticsEnabled`); das erledigt DEVwerft vor jeder Qwen-Sitzung
  (`mcp::ensure_qwen_privacy`).
