# ADR-0093: Antigravity CLI als siebter Agent und ein Ausweg für private Gemini-Konten

- **Status:** angenommen (2026-12-24), ergänzt ADR-0017, ADR-0043, ADR-0059, ADR-0081 und ADR-0086
- **Kontext:** Google hat Gemini CLI zum 18. Juni 2026
  [für private Konten abgeschaltet](https://developers.google.com/gemini-code-assist/docs/deprecations/code-assist-individuals),
  auch für Google AI Pro und Ultra. Weiter geht es mit Gemini Code Assist Standard oder Enterprise und mit
  API-Schlüsseln. Wer sich privat anmeldete, sah in DEVwerft nur `IneligibleTierError`. Googles Nachfolger
  ist Antigravity CLI (`agy`). Fremde Programme um das Google-Konto herum hatten dort zu Sperren geführt,
  deshalb kam vor der Technik die Frage, ob DEVwerft es starten darf.
- **Erlaubt?** Ja. Die [Bedingungen](https://antigravity.google/terms), Abschnitt 6 (gelesen am 24. Dezember
  2026), verbieten, Zugangsdaten in fremder Software zu nutzen, das Programm zu verändern oder Konten zu
  teilen. Ausdrücklich erlaubt ist, das unveränderte Programm über seine Schnittstellen zu nutzen: eine
  fremde Oberfläche über das Agent Client Protocol, der Hintergrundmodus und der Aufruf als Werkzeug. Die
  [FAQ](https://antigravity.google/docs/faq) sagt dasselbe über `agy -p`. DEVwerft startet das installierte
  Programm und fasst die Anmeldung nicht an.
- **Entscheidung:**
  - **Der Ausweg steht dort, wo man hängen bleibt.** `harness::retired` erkennt Googles Meldung und nennt
    statt ihrer beide Wege. Unter „Einrichtung“ stehen sie Schritt für Schritt, solange bei Gemini CLI ein
    Google-Konto oder keine erkennbare Anmeldung vorliegt. Ob ein Konto privat ist, sieht DEVwerft nicht,
    deshalb nennt der Hinweis die Firmenkonten als Ausnahme und sperrt nichts.
  - **Antigravity CLI ist ein Agent wie die anderen** (`harness::antigravity`): alle drei Freiheitsstufen,
    Rückfragen, Fortsetzen, Anhänge, MCP-Server, Einrichtung über `ecc` je Projekt und Wächter.
  - **Mit Rückfragen über ACP** (`agy acp`), in „vorsichtig“ mit dem Modus `accept-edits`. Hat der Nutzer
    dort eingestellt, dass Befehle ohne Frage laufen, gilt das auch über ACP und lässt sich nicht
    umstellen. Dann nimmt die App den Hintergrundmodus und sagt es.
  - **Sonst im Hintergrundmodus mit festen Regeln.** Ohne Regel lehnt `agy` ab, wofür es fragen würde, und
    hört still auf. Nur Verbotenes überspringt es. Deshalb gibt die App je Stufe Verbote mit
    (`--settings`), ergänzt um die eigenen Verbote des Nutzers. Hört es trotzdem still auf, schickt die App
    eine Folgenachricht, höchstens fünfmal. Dafür kommt der Auftrag über stdin.
    `--no-server` hält den Lauf in der Abschottung.
  - **Läufe ohne Aufsicht** sind mit Google-Konto erlaubt (Quelle: FAQ). Bei Gemini CLI bleibt die Regel für
    Google-Konten ungeklärt. Googles Seite zu
    [Läufen ohne Aufsicht](https://antigravity.google/docs/learn/permissions-and-unattended-runs/) nennt `agy -p`
    für Skripte und automatische Prüfungen, private Konten nimmt sie nicht aus.
  - **Anmeldung unter Linux:** `agy` legt sie im Schlüsselbund ab, und den öffnet die Abschottung nicht. Die
    App nennt deshalb `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy login`, damit liegt sie in einer Datei
    unter `~/.gemini`. Der Schalter ist nicht dokumentiert.
  - **MCP:** `agy` ersetzt keine Verweise auf Umgebungsvariablen. Programme erben den Schlüssel aus der
    Sitzung. Server über HTTP, die einen Schlüssel brauchen, lehnt die App ab, statt ihn offen in die Datei
    zu schreiben.
  - **Wächter:** `agy` gibt es nicht auf npm. `scripts/agent-watch.mjs` lädt es von Google und prüft die
    Prüfsumme. Google bietet dort nur die neueste Version an, also prüft auch `--checked` nur diese.
- **Geprüft** mit Antigravity CLI 1.6.4 unter Linux gegen ein nachgebautes Modell: derselbe Wächter wie bei
  den anderen Agenten, ohne Schutz sowie mit einfachem und vollem Schutz.
- **Alternativen:**
  - *Nur der Hinweis:* Private Nutzer hätten in DEVwerft weiter keinen Weg mit ihrem Google-Konto.
  - *Die Anmeldung von Antigravity in einem anderen Agenten nutzen:* genau das verbietet Google.
  - *Den Schlüsselbund in der Abschottung öffnen:* Dann käme jeder Befehl des Agenten an alle Schlüssel.
- **Folgen und Grenzen:**
  - In Googles Forum steht ein
    [Fall](https://discuss.ai.google.dev/t/212134), in dem ein Konto nach `agy -p` gesperrt wurde. Die Ursache
    ist nicht bestätigt, Google verwies danach auf die Erlaubnis in der FAQ. „Einrichtung“ und
    Handbuch nennen das Risiko. Laut FAQ trifft eine Sperre nur Antigravity, nicht das übrige Google-Konto.
  - Nie mit echtem Google-Konto geprüft, auch nicht die Anmeldung in der Datei. Unter Windows und macOS
    nur durch die Tests der CI, nicht mit dem Programm.
  - `agy` meldet Tokens, aber keine Kosten. Ein Budget in Dollar wirkt dort nicht.
  - Die Nutzungsstatistik schaltet die App nur über ACP ab (`--disable-telemetry`). Der Hintergrundmodus kennt
    den Schalter nicht, dort gilt die Einstellung im Konto.
  - Ändert Google die Bedingungen, ist die Regel in `logins/rules.rs` anzupassen.
