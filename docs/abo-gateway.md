# Spezifikation: DEVwerft-Abo-Gateway

Diese Seite beschreibt, was ein Server erfüllen muss, damit Devwerft ihn als Abo-Zugang
nutzen kann. Devwerft selbst betreibt keinen Server. Das Gateway läuft beim Anbieter
(z. B. vor vLLM oder llama.cpp auf eigener Hardware).

## Grundsatz: Zero-Logging

- Eingaben (Prompts), Antworten, Dateien und Tool-Aufrufe werden **nie** gespeichert,
  weder in Logs noch in Datenbanken, Caches auf Platte oder Fehlerberichten.
- Gespeichert werden darf nur, was zur Abrechnung nötig ist: Schlüssel-ID (nicht der
  Schlüssel), Zeitpunkt (auf die Stunde gerundet), Modell, Anzahl Eingabe- und Ausgabe-Tokens.
- Keine IP-Adressen auf Platte. Für Ratenbegrenzung nur im Arbeitsspeicher.
- Reverse-Proxy: Access-Log aus oder ohne Pfad-Parameter und ohne Bodies.
  Beispiele: nginx `access_log off;`, Caddy ohne `log`-Direktive.
- Inferenzserver: Anfrage-Logging aus (vLLM `--disable-log-requests`,
  `--disable-log-stats` optional; llama.cpp ohne `--log-file` und ohne `--verbose`).
- Prompt-Caching nur im Arbeitsspeicher (KV-Cache), nie auf Platte.
- Fehlermeldungen an den Client enthalten keine Inhalte der Anfrage.

## Transport und Anmeldung

- Nur HTTPS (TLS 1.2+), gültiges Zertifikat.
- Ein Schlüssel je Abonnent, gesendet als `Authorization: Bearer <schlüssel>`.
  Für den Anthropic-Weg zusätzlich `x-api-key: <schlüssel>` akzeptieren.
- Schlüssel serverseitig nur als Hash (z. B. Argon2id oder SHA-256 mit Pepper) speichern.
- `401` bei unbekanntem oder gesperrtem Schlüssel, `403` bei abgelaufenem Abo,
  `429` mit `Retry-After` bei Ratenbegrenzung oder aufgebrauchtem Kontingent.

## Endpunkte

Basisadresse für Devwerft: `https://<host>/v1` (OpenAI-Weg) bzw. `https://<host>` (Anthropic-Weg).

| Methode | Pfad | Pflicht | Zweck |
|---|---|---|---|
| GET | `/v1/models` | ja | Modellliste, Format `{"data":[{"id":"qwen3-coder"}]}` |
| POST | `/v1/chat/completions` | ja | OpenAI-Chat inkl. `stream: true` und Tool-Aufrufen (für Qwen Code) |
| POST | `/v1/messages` | empfohlen | Anthropic-Messages inkl. Streaming und Tools (für Claude Code) |
| POST | `/v1/responses` | empfohlen | OpenAI-Responses inkl. Streaming und Tools (für Codex, ADR-0017) |
| GET | `/v1/devwerft/usage` | empfohlen | Verbrauch im laufenden Zeitraum (siehe unten) |

Für die Abrechnung beim Streaming liest das Gateway die Token-Zahlen aus der letzten
Nachricht (`stream_options.include_usage` bzw. `message_delta.usage`), nicht aus dem Text.

### `GET /v1/devwerft/usage`

```json
{
  "plan": "Pro",
  "period_end": "2026-12-31",
  "tokens_used": 1840000,
  "tokens_included": 5000000
}
```

`tokens_included` ist `null` bei unbegrenzten Tarifen. Fehlt der Endpunkt (`404`), blendet
Devwerft die Verbrauchsanzeige aus.

## Prüfliste vor dem Start

1. Testanfrage mit eindeutigem Text senden, danach alle Logs und Datenträger nach dem Text
   durchsuchen: kein Treffer.
2. `GET /v1/models` mit falschem Schlüssel liefert `401`.
3. Qwen Code und Claude Code mit Devwerft gegen das Gateway laufen lassen
   (Testplan: `docs/evals/modell-backends.md`).
4. Datenschutzerklärung nennt genau die gespeicherten Abrechnungsdaten.
