# ADR-0015: Kopplung Desktop ↔ Handy: Protokoll und Vertrauen

- **Status:** angenommen (2026-12-18), ergänzt ADR-0005
- **Kontext:** Der Mobile-Begleiter soll den eigenen Desktop von überall erreichen, ohne dass
  DEVwerft einen Server betreibt, und kein fremdes Gerät darf mitlesen.
- **Entscheidung:**
  - Eigenes Crate `devwerft-link` auf Basis von iroh 1.x (QUIC, Geräte sind Ed25519-Schlüssel).
    ALPN `devwerft/begleiter/1`, Nachrichten als JSON-Zeilen auf einem Stream, höchstens 256 KiB.
  - Der Desktop-Schlüssel liegt im Schlüsselbund (`link-secret-key`), die gekoppelten Geräte
    (nur öffentliche Schlüssel, Name, Datum) in `devices.json`.
  - **Koppeln:** Der Desktop zeigt einen QR-Code mit Ticket `DEVWERFT1:<base64url-JSON>`
    (Adresse, Einmal-Code aus 24 Zeichen, Name). Der Code gilt 5 Minuten und für ein Gerät;
    nach 5 falschen Versuchen endet die Kopplung. Vergleich in konstanter Zeit.
  - **Danach:** Nur Geräte aus der Liste werden angenommen; iroh prüft beim Verbindungsaufbau,
    dass das Gegenüber den Schlüssel besitzt. „Entfernen“ löscht das Gerät und trennt es sofort.
  - **Inhalt:** Status (letzte Sitzungen) und Live-Ereignisse der Sitzungen, so wie die
    Desktop-Oberfläche sie sieht. Nichts davon wird gespeichert.
  - **Netz:** Direkte Verbindungen, sonst über die öffentlichen iroh-Relays von n0. Die Relays
    sehen nur verschlüsselte Pakete. Ein eigener Relay ist später einstellbar.
  - Der Endpunkt startet erst beim ersten Koppeln oder beim App-Start, wenn schon ein Gerät
    gekoppelt ist.
- **Folgen:** Kein Konto, kein Server, keine Telemetrie. Seit ADR-0026 beantwortet das Handy auch
  Rückfragen und Freigaben;
  Aufgaben vom Handy starten folgt als eigene Protokollversion.
- **Nachtrag (2026-12-22, Projekt-Übersicht, Fernsteuerung & eigenes Relay):**
  - Das Protokoll wird abwärtskompatibel erweitert um `projects` (Desktop liefert `ProjectBrief`
    mit `id`, `name`, `branch`, `dirty`, `running` sowie den Schalter `remote_control`),
    `start` (`project_id`, `kind`: `session` | `flow`, `task`, optional `harness`) und
    `stop` (`session`). Antworten kommen als `action-result` (`ok`, optional `session`, `message`).
  - **Opt-in-Fernsteuerung:** Standardmäßig ist `remote_control` deaktiviert (`false`) und wird in
    `link-settings.json` gespeichert. Solange sie aus ist, weist der Desktop `start` und `stop`
    explizit ab; Status, Live-Ereignisse, Projekt-Übersicht und Antworten auf Rückfragen bleiben
    nutzbar.
  - **Pfad-Sicherheit:** Das Handy sendet niemals Dateisystempfade. Der Desktop löst `project_id`
    ausschließlich über `ProjectRegistry` auf und startet Fern-Sitzungen und -Abläufe mit
    vorsichtiger Autonomie (`Careful`) und aktiven Rückfragen (`ask = true`).
  - **Eigenes Relay:** Optional lässt sich eine eigene Relay-URL (`https://…` oder lokal
    `http://localhost`/`127.0.0.1`/`[::1]`, ohne eingebettete Zugangsdaten) einstellen. Sie wird
    vor dem Speichern über `validate_relay_url` geprüft und per `iroh::RelayMode::Custom` genutzt.

