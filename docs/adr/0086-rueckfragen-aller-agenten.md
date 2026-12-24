# ADR-0086: Rückfragen auch von Codex, Qwen Code und Gemini CLI

- **Status:** angenommen (2026-12-24), ergänzt ADR-0017, ADR-0026, ADR-0059, ADR-0079 und ADR-0082
- **Kontext:** Seit ADR-0082 fragen Claude Code, Kimi Code und OpenCode nach. Codex, Qwen Code und
  Gemini CLI lehnten weiter still ab, was über die Freiheit hinausging. Qwen Code und Gemini CLI sprechen
  ACP, Codex nur über einen fremden Adapter. Codex bringt aber den
  [App Server](https://developers.openai.com/codex/app-server) mit: JSON-RPC über stdin und stdout, mit
  Freigaben, Fragen und dem Restkontingent des Kontos.
- **Entscheidung:**
  - **Ein gemeinsamer Vertrag** (`harness::dialog`): ACP und App Server sind beide Zustandsautomaten ohne
    Programmstart, Zeilen rein, `SessionEvent` und Zeilen raus. Oberfläche, Handy und Posteingang
    bleiben unverändert.
  - **Wann:** nur mit „Rückfragen an mich“. Ohne laufen alle drei wie in ADR-0017. Gemini CLI geht den
    neuen Weg nur in „vorsichtig“, denn in den anderen Stufen gibt es nichts zu fragen.
    Claude Code startet weiter direkt.
  - **Rückfall mit Hinweis:** Zu jedem dieser Starts, auch bei OpenCode, gehört der bisherige Befehl. Endet
    das Programm oder antwortet es 60 Sekunden lang nicht, bevor der Auftrag angekommen ist, startet die App
    den bisherigen Weg und sagt, dass der Agent jetzt nicht nachfragt und auslässt, was er nicht darf. Ist
    der Auftrag angekommen, gibt es keinen zweiten Anlauf, sonst liefe er doppelt. Eine fehlende Anmeldung
    löst auch keinen aus: Der alte Weg scheiterte genauso.
  - **Codex, vorsichtig:** Codex fragt vor jedem Befehl (`untrusted`). Damit das nicht bei jedem `ls`
    stört, nimmt die App an, was nachweislich nur liest, und Dateien im Projekt (`harness::harmless`). Im
    Zweifel fragt sie. Codex' eigener Einschätzung (`commandActions`) glaubt sie nicht. `.git`, `.codex`
    und `.agents` fragen immer.
  - **Codex, selbstständig:** arbeitet in seiner Sandbox und fragt, wenn er heraus will (`on-request`),
    etwa ins Netz. **Nur lesen** bleibt `read-only` ohne Freigaben.
  - **Jede Freigabe einmal**, wie in ADR-0082. Mehr Rechte für den ganzen Lauf vergibt die App nie. Bittet
    ein MCP-Server von Codex um etwas, kommt das als Freigabe oder Frage an. Die Begründung einer
    Ablehnung bekommt Codex als Nachricht mitten im Lauf (`turn/steer`).
  - **Restkontingent:** Codex meldet, wie viel vom Kontingent übrig ist und wann es neu zählt. Das steht in
    der freien Sitzung unter der Agentenauswahl, nur im Speicher und nicht im Verlauf. Abgelaufene
    Zeiträume verschwinden. Mit eigenem Modell fragt die App nicht danach. Ans Handy geht es nicht, ältere
    Begleiter kennen die Nachricht nicht.
- **Geprüft** mit Codex 0.163 und 0.180, Qwen Code 0.26 und 0.31 und Gemini CLI 0.65 und 0.74 gegen ein
  nachgebautes Modell: Der Wächter (ADR-0059) gibt jetzt allen sechs Agenten denselben Auftrag mit einer
  Frage, einer abgelehnten und einer erteilten Freigabe. Sitzungen des alten Wegs gehen auf dem neuen
  weiter, auch mit Bildern. In der App unter Linux liefen alle drei Agenten durch, bei Codex mit nachgestellter
  Anmeldung samt Restkontingent, Ablehnung mit Begründung und dem Hinweis beim Rückfall.
- **Alternativen:**
  - *Codex über den ACP-Adapter:* ein weiteres Paket zwischen App und Agent, und das Restkontingent fehlt.
  - *Codex `on-request` auch in „vorsichtig“:* Dann liefen Befehle im Projekt ohne Frage.
  - *Immer der neue Weg:* Ohne Rückfragen bringt er nichts, und der alte ist länger erprobt.
- **Folgen und Grenzen:**
  - Gemini CLI schaltet sein Werkzeug für Fragen über ACP ab und bittet nur um Freigaben. Die App sagt das.
  - Eine Freigabe an Codex 0.163 lässt den Befehl außerhalb von Codex' eigener Sandbox laufen. Die
    Abschottung der App (ADR-0043) gilt weiter, unter Windows gibt es sie nicht.
  - Fällt OpenCode auf den alten Weg zurück, können die Kosten dieses Laufs zu niedrig gezählt sein.
  - Der Schalter für Fragen heißt in Codex „in Entwicklung“ (`default_mode_request_user_input`). Fällt er
    weg, bleiben die Freigaben, und der Wächter meldet es.
  - Geführter Ablauf und parallele Agenten fragen weiter nicht nach.
  - Nicht geprüft: mit angemeldetem Konto und echtem Modell, und die App unter Windows und macOS. Am
    Handy ist der Weg derselbe wie in ADR-0082, mit diesen drei Agenten aber nicht eigens geprüft.
