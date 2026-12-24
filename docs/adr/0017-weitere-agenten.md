# ADR-0017: Weitere Agenten: Codex, Kimi Code, OpenCode, Gemini CLI

- **Status:** angenommen (2026-12-18), für OpenCode ergänzt durch ADR-0048
- **Kontext:** ECC 2.2 ist cross-harness. Neben Claude Code und Qwen Code sollen Codex,
  Kimi Code, OpenCode und Gemini CLI als gleichwertige Agenten laufen, mit derselben
  Arbeitsweise, denselben Freiheitsstufen und eigenen Modell-Backends (ADR-0014). Die
  Oberfläche zeigt keine ECC-Begriffe (ADR-0008).
- **Entscheidung:**
  - **Einrichtung** über die offiziellen Wege von ECC 2.2:
    - Codex und Kimi Code über die geführte Installation
      (`ecc install --guided --harness codex|kimi --yes --json`). Codex bekommt ECC als
      eigenes Plugin; ob es aktiv ist, zeigt `codex plugin list` (`ecc doctor` sieht es nicht).
      Kimi Code wird je Projekt unter `./.kimi-code` eingerichtet.
    - OpenCode (`~/.config/opencode`) und Gemini CLI (je Projekt unter `./.gemini`) über die
      ECC-Adapter (`ecc install --target … --profile developer`).
    - Projektbezogene Ziele werden im Projektordner geprüft und eingerichtet, beim ersten Start
      einer Sitzung oder eines Ablaufs dort. Die Einrichtungsseite zeigt sie als
      „Wird je Projekt eingerichtet“, solange kein Projekt bekannt ist.
  - **Aufruf** ohne Shell, die Aufgabe bleibt ein eigenes Argument:
    - Codex: `codex exec --json … [resume <id>] -- <aufgabe>`, Arbeitsweise als
      `developer_instructions`.
    - Kimi Code: `kimi --prompt=<arbeitsweise + aufgabe> --output-format stream-json [--session=<id>]`.
    - OpenCode: `opencode run --format json … [--session <id>] -- <arbeitsweise + aufgabe>`.
    - Gemini CLI: `gemini --prompt=<arbeitsweise + aufgabe> --output-format stream-json
      --approval-mode … --skip-trust [--resume <id>]`.
    - Ohne eigene Systemanweisung steht die Arbeitsweise vor der ersten Aufgabe einer Sitzung.
  - **Freiheitsstufen** (Nur lesen / Vorsichtig / Selbstständig):

    | Agent | Nur lesen | Vorsichtig | Selbstständig |
    |---|---|---|---|
    | Codex | Sandbox `read-only` | Sandbox `workspace-write`, keine Rückfragen | wie Vorsichtig (Nachtrag) |
    | OpenCode | Agent `plan`, Bearbeiten und Befehle verboten | Bearbeiten ja, Befehle nein | `--auto` |
    | Gemini CLI | `plan` | `auto_edit` | `yolo` |
    | Kimi Code | – | – | immer (der Hintergrundmodus kennt keine Stufen) |

    Kimi Code steht deshalb nur in der freien Sitzung zur Wahl; der geführte Ablauf plant
    nur lesend (ADR-0012). Freigaben für OpenCode gehen über `OPENCODE_CONFIG_CONTENT` und
    gelten nur für den einen Lauf.
  - **Modell-Backends:** Codex nimmt OpenAI-kompatible Profile über einen Laufzeit-Anbieter
    (`-c model_providers.devwerft=…`, Schlüssel über `DEVWERFT_MODEL_KEY`) und braucht die
    Responses-API (`/v1/responses`). Kimi Code nimmt OpenAI- und Anthropic-Profile über
    `KIMI_MODEL_*`. OpenCode nimmt beide über einen Laufzeit-Anbieter in
    `OPENCODE_CONFIG_CONTENT` (Schlüssel als `{env:DEVWERFT_MODEL_KEY}`). Gemini CLI nutzt nur
    die eigene Anmeldung. Schlüssel stehen nie in Argumenten.
  - **Datenschutz:** Telemetrie und Selbst-Updates werden je Lauf abgeschaltet, wo das Harness
    es erlaubt (`KIMI_DISABLE_TELEMETRY`, `GEMINI_TELEMETRY_ENABLED=false`,
    OpenCode `share: disabled` und `autoupdate: false`).
  - **Ausgabe:** Je Harness ein eigener Leser (`StreamFormat`), der in dieselben Ereignisse
    übersetzt. Formate ohne Schlussereignis (Kimi Code, OpenCode) schließt Devwerft beim
    Prozessende selbst ab, mit letzter Antwort, Sitzungs-ID und Kosten.
- **Folgen:** Die Testdaten unter `crates/devwerft-core/tests/fixtures/streams` stammen aus
  echten Läufen der CLIs (Codex 0.179, Kimi Code 2.9, OpenCode 1.19, Gemini CLI 0.74) gegen ein
  Test-Modell. Ändern die CLIs ihr Format, fallen die Tests mit neuen Mitschnitten auf.
  Selbst gehostete Server ohne Responses-API funktionieren mit Codex nicht; Qwen Code, Kimi
  Code und OpenCode bleiben dort die Wahl.
- **Nachtrag (2026-12-23), Codex „Selbstständig“:** Ursprünglich lief diese Stufe mit
  `--sandbox workspace-write --approve-for-me`. Codex lehnt diese Kombination ab (nachgestellt mit
  0.150 bis 0.180), ältere Versionen (bis mindestens 0.145) kennen die Option gar nicht.
  `--approve-for-me` allein startet, führt aber Befehle, die der automatische Prüfer freigibt, ohne
  Sandbox aus: Im Versuch mit 0.180 entstand so eine Datei außerhalb des Projekts. Deshalb nutzt
  „Selbstständig“ `workspace-write` mit `approval_policy="never"`. Codex arbeitet ohne Rückfragen im
  Projekt, und Wünsche nach mehr Rechten lehnt es ab, auch in fortgesetzten Sitzungen. Geprüft mit
  0.100, 0.130, 0.145, 0.150, 0.170, 0.179 und 0.180. Preis: Bei Codex sind „Vorsichtig“ und
  „Selbstständig“ gleich, und solange seine eigene Sandbox läuft, haben seine Befehle kein Netz
  (etwa für `npm install`).
- **Nachtrag (2026-12-24), Kimi Code:** Über ACP gelten jetzt alle drei Stufen, „nur lesen“ ab Version 2.11
  (ADR-0082). Der Hintergrundmodus bleibt nur für den ersten Auftrag in „selbstständig“.
- **Nachtrag (2026-12-24), Rückfragen:** Mit „Rückfragen an mich“ laufen Codex über seinen App Server und Qwen
  Code und Gemini CLI über ACP. Die Tabelle oben gilt ohne Rückfragen weiter (ADR-0086).
