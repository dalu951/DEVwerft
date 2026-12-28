# ADR-0113: Gemini darf Baudateien schreiben, und ein neues Produkt braucht einen Testlauf

- **Status:** angenommen (2026-12-27), ergänzt ADR-0017, ADR-0039 und ADR-0086
- **Kontext:** Im ersten vollständigen Probebau mit Gemini CLI 0.74.1 liefen alle sechs Schritte durch, das Produkt
  ließ sich aber weder starten noch testen: Es gab keine `package.json`. Gemini CLI schützt Baudateien
  (`package.json`, `Cargo.toml`, `Dockerfile`, `Makefile` und andere) und schreibt sie nur mit Erlaubnis. Im
  Hintergrund kann es niemanden fragen und lehnt ab, auch in „yolo“. Der Agent schrieb das in jede Antwort, die App
  las es nicht. Sie meldete „Keine automatischen Prüfungen vorhanden“ und baute für rund 20 $ weiter.
- **Optionen für Gemini:** dem Agenten sagen, er solle die Datei über die Shell anlegen (umgeht den Schutz, und in
  „vorsichtig“ gibt es keine Shell) · die App legt die `package.json` selbst an (hilft nur bei Node und nur beim ersten
  Mal, jedes neue Paket scheitert wieder) · ACP, wo Gemini CLI fragt und die App antwortet
- **Entscheidung:**
  - **Gemini CLI schreibt immer über ACP** (`gemini --acp`), auch ohne „Rückfragen an mich“. Nur „Nur lesen“ bleibt beim
    alten Weg.
  - **Die App erlaubt genau eines selbst** (`AcpOrder::edits`): Änderungen an Dateien, die nachweislich im Projekt liegen
    (`harmless::may_edit`, also nicht in `.git`). Das ist, was „vorsichtig“ verspricht. Befehle, Ziele außerhalb und
    Anfragen ohne Pfad lehnt sie weiter ab. Mit „Rückfragen an mich“ entscheidet in „vorsichtig“ der Mensch.
  - **Ein neues Produkt braucht einen Testlauf** (`FlowLimits::needs_tests`). Findet die App in „Mein Produkt“ keinen,
    fordert sie ihn schon beim Schreiben der Tests nach. Fehlt er nach der Umsetzung noch immer, gilt das wie
    eine rote Prüfung: Der Agent bessert nach, danach gilt der Schritt als festgefahren (ADR-0112). „Feature bauen“ in fremden Projekten geht
    weiter auch ohne Prüfungen.
- **Geprüft** mit Gemini CLI 0.65.0 und 0.74.1 gegen ein nachgebautes Modell, mit und ohne Abschottung. Der Wächter
  (ADR-0059) schreibt jetzt bei Gemini auch eine `package.json` und schlägt mit der alten Anbindung fehl.
- **Mit echtem Modell geprüft** (2026-12-28, Gemini 4 Neon, derselbe Auftrag): Die `package.json` entstand im ersten
  Schritt, die Tests liefen von Anfang an. Das Produkt wurde ganz fertig, mit fünf Funktionen, 153 grünen Tests und ohne
  offene Nacharbeit (Zahlen in ADR-0111).
- **Grenzen:** Kommt ACP nicht zustande, arbeitet Gemini CLI auf dem alten Weg, und Baudateien fehlen weiter. Das sagt
  die App dazu. Es passiert vor allem, wenn die Anmeldung nur in der Umgebung steht (`GOOGLE_GENAI_USE_VERTEXAI`,
  `GOOGLE_GENAI_USE_GCA`): Über ACP übersieht Gemini CLI sie. Einmal `gemini` starten und die Anmeldung wählen genügt.
  Vorgeben kann die App sie nicht, denn eine Vorgabedatei muss dem Systemverwalter gehören, und `authenticate`
  schriebe in die Einstellungen des Nutzers.
- **Folgen:** Den Verbrauch nennt Gemini CLI über ACP samt Zwischengespeichertem in der Eingabe, die App zählt es nicht
  noch einmal dazu. Das Modell steht erst am Ende des Auftrags fest.
