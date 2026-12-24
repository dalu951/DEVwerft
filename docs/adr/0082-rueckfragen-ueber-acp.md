# ADR-0082: Rückfragen von Kimi Code und OpenCode über ACP

- **Status:** angenommen (2026-12-24), ergänzt ADR-0017, ADR-0026, ADR-0039, ADR-0048, ADR-0077 und ADR-0078
- **Kontext:** Nur Claude Code konnte unterwegs nachfragen (ADR-0026). Kimi Code lief im
  Hintergrundmodus `--prompt`, der alles erlaubt. Es gab dort weder „nur lesen“ noch „vorsichtig“, und
  „Mein Produkt“ schloss Kimi aus. Kimi Code und OpenCode sprechen beide das
  [Agent Client Protocol](https://agentclientprotocol.com) (ACP): JSON-RPC über stdin und stdout, mit
  Nachrichten für Freigaben und Fragen.
- **Entscheidung:**
  - **Ein Client für Fassung 1** (`harness::acp`) neben den bisherigen Adaptern. Er startet nichts und
    schreibt nichts, sondern übersetzt Zeilen in dieselben `SessionEvent` wie bisher. Oberfläche, Handy
    und Posteingang bleiben unverändert. Eine Bibliothek nutzen wir nicht: Gebraucht werden sechs
    Methoden, das Rust-Paket bringt eine eigene asynchrone Laufzeit mit. Fassung 2 bleibt aus.
  - **Wann:** OpenCode nur mit „Rückfragen an mich“, sonst wie in ADR-0048. Kimi Code immer, außer beim
    ersten Auftrag in „selbstständig“ ohne Rückfragen.
  - **Jede Freigabe einmal:** Die App wählt nie „immer erlauben“. Was sie nicht versteht, lehnt sie ab.
    Zeigt der Agent nur eine Kurzfassung des Befehls, nimmt sie den ganzen aus dem Arbeitsschritt davor.
  - **Kimi, nur lesen:** Der Plan-Modus ist keine Schreibsperre. Mit echtem Kimi Code schrieb darin ein
    Unteragent, und Befehle liefen, sobald der Nutzer sie dauerhaft erlaubt hatte. Stattdessen schaltet
    `KIMI_CODE_TOOLS_DISABLED` alle Werkzeuge ab, die etwas ändern, starten oder vormerken, auch für
    Unteragenten. Das gibt es ab 2.11. Ältere Versionen bieten „nur lesen“ nicht an, und der Start prüft
    die Version noch einmal. Sperren aus den Einstellungen des Nutzers kommen dazu.
  - **Kimi, mehr Rechte als vorher:** Kimi Code hält mit dem ersten Auftrag einer Unterhaltung fest,
    welche Werkzeuge das Modell kennt. Nach „nur lesen“ fehlten ihm beim Umsetzen die Schreibwerkzeuge.
    Steht das in seiner Ablage, beginnt `harness::kimi` eine neue Unterhaltung und gibt ihr das bisherige
    Gespräch mit. Die umgekehrte Richtung braucht nichts: Sperren gelten auch in alten Unterhaltungen.
  - **Alles, was „nur lesen“ braucht, geht jetzt auch mit Kimi** ab 2.11: „Mein Produkt“, geführter Ablauf,
    Ideen, Prüfung von Pull Requests, Automationen. Ob es das ohne Aufsicht darf, entscheidet die Anmeldung
    (ADR-0081). Darf es nicht, entfällt die tägliche Pflege eines fertigen Produkts still, statt sich jeden
    Tag zu melden.
  - **OpenCode 1** reicht Freigaben von Unteragenten nicht weiter und bliebe daran für immer hängen.
    Mit Rückfragen sind Unteragenten dort deshalb gesperrt. Es öffnet außerdem einen Anschluss auf dem
    Rechner, den die App mit einem zufälligen Passwort schützt.
  - **OpenCode 2** bricht nach einer Ablehnung ab. Die App schickt den Hinweis des Menschen dann als
    nächste Nachricht, höchstens fünfmal von selbst.
- **Geprüft** mit Kimi Code 2.3 und 2.11 sowie OpenCode 1.19 und 2.6 gegen ein nachgebautes Modell: Der
  Wächter (ADR-0059) prüft jetzt Rückfragen, Ablehnung, eigene Antworten, die Schreibsperre von Kimi trotz
  „alles erlaubt“ und den Wechsel zu mehr Rechten. Zur Gegenprobe fehlte die Sperre einmal, und er schlug
  an. In der App unter Linux beantwortet: Fragen und Freigaben am Rechner und am Handy mit beiden Agenten.
  „Mein Produkt“ lief mit Kimi Code von der Idee bis zum im Browser ausprobierten Ergebnis.
- **Alternativen:**
  - *Plan-Modus von Kimi:* sieht nach „nur lesen“ aus, hält aber nicht, siehe oben.
  - *Unterhaltung vorab ohne Sperre anlegen:* Kimi hält die Werkzeuge erst beim ersten Auftrag fest.
  - *Ein eigener Server je Agent* (`opencode serve`): mehr Angriffsfläche, und Kimi bräuchte trotzdem ACP.
- **Folgen und Grenzen:**
  - OpenCode 1 stellt über ACP keine Fragen, es bittet nur um Freigaben. Es meldet dort auch zu wenig Tokens.
  - Kimi Code meldet weder Tokens noch Kosten, das Budget kann nicht mitzählen.
  - „Vorsichtig“ mit Kimi: Verweise im Projekt, die nach draußen zeigen, hält nur die Abschottung auf (ADR-0043).
  - Beginnt Kimi eine neue Unterhaltung, fehlen darin Ergebnisse von Werkzeugen, und von sehr langen
    Gesprächen bleiben der erste Auftrag und das Ende.
  - Der geführte Ablauf und parallele Agenten fragen weiter nicht nach.
  - Am Handy steht unter einem fertigen Produkt auch dann „Ich sehe jeden Tag nach“, wenn die Anmeldung das
    nicht erlaubt. Am Rechner stimmt der Satz.
  - Nicht geprüft: mit angemeldetem Konto und echtem Modell, und die App unter Windows und macOS.
- **Nachtrag (2026-12-24):** Qwen Code und Gemini CLI nutzen denselben Client, Codex seinen App Server. Fällt
  der Weg aus, startet der bisherige mit einem Hinweis (ADR-0086).
