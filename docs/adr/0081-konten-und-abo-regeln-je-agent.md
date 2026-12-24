# ADR-0081: Konten und Abo-Regeln je Agent

- **Status:** angenommen (2026-12-24), ergänzt ADR-0014, ADR-0049, ADR-0062, ADR-0077 und ADR-0079
- **Kontext:** Automationen, CI-Wächter, Ideensuche, PR-Prüfung, Vorgemerktes und „Mein Produkt“ starten
  Agenten, ohne dass jemand zusieht. Manche Abos verbieten genau das, und wer sich nicht daran hält,
  riskiert sein Konto. DEVwerft wusste bisher nicht, womit ein Agent angemeldet ist, und hielt sich nur
  bei vorgemerkter Arbeit mit Kimi Code zurück. Alle anderen Startwege prüften nichts.
- **Entscheidung:**
  - **Art der Anmeldung erkennen:** `logins::detect` liest die Einstellungen des Agenten in derselben
    Reihenfolge wie er selbst und liefert nur die Art: Abo, Konto, API-Schlüssel, Cloud oder eigener
    Server. Entscheidend ist die Adresse, denn auch Abos geben „API-Schlüssel“ aus. Ein Schlüssel
    verlässt das Modul nie, auch nicht in Fehlern oder im Protokoll.
  - **Regeln mit Quelle und Datum** stehen an einer Stelle, `logins::rules`. Die Oberfläche zeigt beides.
  - **Jeder Startweg sagt, ob jemand dabei ist:** `commands::models::session_env` verlangt `Watch::Present`
    oder `Watch::Alone`. Ohne diese Angabe übersetzt der Code nicht. `Present` heißt: Ein Mensch hat
    diesen Lauf gerade selbst angestoßen, am Rechner oder am gekoppelten Handy.
  - **Umleiten nur auf Wunsch:** Unter „Modelle“ wählt der Mensch je Agent ein Modell, das ohne Aufsicht
    einspringt. Zur Wahl stehen nur erlaubte. Von selbst nimmt DEVwerft keines, denn es könnte Geld
    kosten und den Code an einen anderen Anbieter schicken. Ohne Wahl startet nichts, und der Grund
    steht an Ort und Stelle und in „Wartet auf dich“. Den Eintrag kann man abhaken und es dabei belassen.
  - **Vorher prüfen:** Ein verwehrter Lauf verbraucht weder Termin, Ereignis noch Reparaturversuch.
  - **Im Zweifel das Strengere:** Ist die Regel unklar oder die Anmeldung nicht erkennbar und könnte ein
    strenges Abo dahinterstehen, startet nichts ohne den Menschen. „Trotzdem starten“ gibt es nicht.
  - **Modellvergleiche** beginnt zwar ein Mensch, sie sind aber Stapelläufe. Mit Abos, die nur Arbeit
    unter Aufsicht erlauben, lehnt DEVwerft sie ab.
- **Regeln, gelesen am 24.12.2026:**

  | Anmeldung | Ohne Aufsicht | Grundlage |
  |---|---|---|
  | Kimi-Abo | nein | [Community Guidelines](https://www.kimi.com/code/docs/en/kimi-code/community-guidelines.html): nur persönliche, interaktive Nutzung |
  | Alibaba Coding Plan, Token Plan | nein | [FAQ](https://www.alibabacloud.com/help/en/model-studio/coding-plan-faq), [Token Plan](https://www.alibabacloud.com/help/en/model-studio/token-plan-permissions-and-usage): keine Skripte und Stapel |
  | Claude-Abo | ja | [Anmeldung](https://code.claude.com/docs/en/authentication): `claude setup-token` für Skripte, im Rahmen [gewöhnlicher eigener Nutzung](https://code.claude.com/docs/en/legal-and-compliance) |
  | ChatGPT-Konto | ja | [Non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode): möglich, für Automatisierung wird ein API-Schlüssel empfohlen |
  | Google-Konto | unklar, also nein | [Bedingungen](https://github.com/google-gemini/gemini-cli/blob/main/docs/resources/tos-privacy.md): Fremdsoftware darf die Anmeldung nicht nutzen, zu Programmen, die Gemini CLI starten, steht dort nichts |
  | Qwen-Konto | unklar, also nein | [Anmeldung](https://qwenlm.github.io/qwen-code-docs/en/users/configuration/auth/): für unbeaufsichtigte Läufe wird ein API-Schlüssel genannt |
  | API-Schlüssel, Cloud, eigener Server | ja | Abrechnung nach Verbrauch oder eigene Hardware |

- **Alternativen:**
  - *Bei Kimi immer verbieten:* so war es bisher. Wer nach Verbrauch bezahlt, darf aber mehr.
  - *Von selbst das nächste erlaubte Modell nehmen:* bequem, trifft aber eine Entscheidung über Geld und
    Datenweitergabe, die dem Menschen gehört.
  - *Mehrere Konten je Projekt:* Die gelesenen Bedingungen klären nicht, ob man Konten wechseln darf, um
    Grenzen zu umgehen. Kontenprofile gibt es deshalb nicht, bis ein Anbieter das ausdrücklich erlaubt.
- **Folgen und Grenzen:**
  - Die Regeln sind eine Lesart zum genannten Datum und keine Rechtsberatung. Ändert ein Anbieter seine
    Bedingungen, muss `logins::rules` samt Datum nachgezogen werden.
  - Erkannt wird, was in den bekannten Dateien und Variablen steht. Liegt die Anmeldung im Schlüsselbund,
    bleibt sie unbekannt. Für die Anzeige fragt DEVwerft dann Claude Code selbst
    (`claude auth status`) und verwendet aus der Antwort nur die Art.
  - Zieht Claude Code seine Adresse aus `settings.json`, schlägt sie ein Modell aus DEVwerft
    (nachgestellt mit 2.1.357). Die Erkennung berücksichtigt das, die Adresse bleibt aber die des Agenten.
  - Unteragenten an einem strengen Abo sperren den ganzen Lauf, auch wenn das Hauptmodell erlaubt wäre.
  - Ob der Mensch nach dem Start wirklich zusieht, weiß DEVwerft nicht.
