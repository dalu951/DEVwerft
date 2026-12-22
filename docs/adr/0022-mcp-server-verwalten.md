# ADR-0022: MCP-Server für alle Agenten verwalten

- **Status:** angenommen (2026-12-19)
- **Kontext:** Jeder Agent legt seine MCP-Server in einer eigenen Datei und Schreibweise ab.
  ECC bringt einen Katalog empfohlener Server mit (`mcp-configs/mcp-servers.json`), dessen
  Einträge Platzhalter wie `YOUR_GITHUB_PAT_HERE` enthalten. Zugangsdaten dürfen nicht im Klartext
  in Konfigurationsdateien oder im Repo landen (AGENTS.md, Regel 6).
- **Entscheidung:**
  - **Ein neutrales Modell** (`McpServer`: Programm mit Argumenten und Umgebung oder Adresse mit
    Headern). Verweise auf geheime Werte stehen darin als `${VAR}`.
  - **Ziele und Schreibweisen:**

    | Agent | Alle Projekte | Ein Projekt | Verweis |
    |---|---|---|---|
    | Claude Code | `~/.claude.json` über `claude mcp add-json/remove -s user` | `.mcp.json` | `${VAR}` |
    | Codex | `~/.codex/config.toml` | `.codex/config.toml` | `env_vars`, `bearer_token_env_var`, `env_http_headers` |
    | Gemini CLI | `~/.gemini/settings.json` | `.gemini/settings.json` | `${VAR}` |
    | Qwen Code | `~/.qwen/settings.json` | `.qwen/settings.json` | `${VAR}` |
    | OpenCode | `~/.config/opencode/opencode.json` | `opencode.json` | `{env:VAR}` |

    `~/.claude.json` schreibt Claude Code laufend selbst, deshalb nur über dessen Werkzeug.
    Codex-TOML wird mit `toml_edit` bearbeitet, Kommentare und Reihenfolge bleiben. In JSON-Dateien
    bleiben alle anderen Einstellungen erhalten, die Schlüssel werden aber alphabetisch sortiert
    (`serde_json` ohne `preserve_order`, das würde andere JSON-Ausgaben im Workspace ändern).
    OpenCode 2 (`mcp.servers`) wird erkannt.
  - **Geheime Werte** liegen im Schlüsselbund (`mcp:<VAR>`), ihre Namen in `mcp-secrets.json`
    im App-Ordner. Sitzungen und geführte Abläufe bekommen sie als Umgebungsvariablen. Für
    Umgebungsvariablen eines Programms ist `VAR` der Name der Variable selbst (Codex kann nur
    gleichnamige Variablen durchreichen), für Header `DEVWERFT_MCP_<SERVER>_<HEADER>`.
  - **Katalog** aus dem installierten ECC-Paket; Platzhalter werden zu Feldern, Felder mit
    Namen wie TOKEN/KEY/SECRET/PAT/AUTH gelten als geheim. Einträge mit festem Pfad zu einem
    selbst gebauten Programm werden ausgelassen.
- **Folgen:** Ein Server wird mit einem Klick bei allen gewählten Agenten eingetragen. Außerhalb
  von DEVwerft gestartete Agenten sehen die geheimen Werte nicht, bis sie in der Umgebung stehen.
- **Nachtrag (Sicherheitshärtung):**
  - `session_secrets` liefert nur Variablen, die tatsächlich von MCP-Servern des gewählten
    Agenten (global oder im Projektordner) referenziert werden; der Ludmanager-Schlüssel wird
    nicht mehr blind an jede Sitzung/jeden Flow durchgereicht.
  - `mcp_add_catalog` und `mcp_add_custom` speichern Geheimnisse erst *nach* erfolgreicher
    Installation; `mcp_add_custom` prüft HTTP-URLs (HTTPS oder Loopback, keine Userinfo) und
    blockiert gefährliche/reservierte Variablennamen (`PATH`, `LD_*`, `DYLD_*`, `GIT_*`, `DEVWERFT_*`, …).
  - `mcp_remove` und `ludmanager_disconnect` entfernen verwaiste Einträge sowohl aus dem
    Schlüsselbund als auch aus `mcp-secrets.json`.
- **Nachtrag (Kimi Code):** Kimi Code liest `~/.kimi-code/mcp.json` und je Projekt
  `.kimi-code/mcp.json`, ersetzt darin aber keine `${VAR}`-Verweise. DEVwerft schreibt deshalb
  Bearer-Token als `bearerTokenEnvVar`. Geheime Umgebungsvariablen erben die Programme aus der
  Sitzung; ihre Namen stehen im Feld `devwerftEnv`, das Kimi überliest und an dem DEVwerft erkennt,
  welche Werte die Sitzung braucht. Andere Verweise meldet DEVwerft als nicht unterstützt.
  Server für nur ein Projekt lädt Kimi erst, wenn man dem Ordner in Kimi vertraut. DEVwerft umgeht
  das nicht, weil ein fremdes Repository sonst eigene Programme starten könnte.
