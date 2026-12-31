# ADR-0149: „Heute Nacht bauen“ und feste Arbeitszeiten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0079, ADR-0081 und ADR-0116
- **Kontext:** Ein Bau dauert oft über eine Stunde und braucht viel Kontingent, meist genau dann, wenn der Mensch beides
  selbst braucht. Vormerken ging nur nach einer Nutzungsgrenze (ADR-0079).
- **Optionen:** eine Automation (ADR-0077; sie kennt „Mein Produkt“ nicht und wiederholt sich) · ein eigener Zeitplan neben
  dem Weg (zwei Stände, die sich widersprechen können) · die vorhandene Pause `Status::Waiting` mit neuen Gründen
- **Entscheidung:**
  - **Vormerken ist eine Pause mit Uhrzeit.** `Journey::plan_start` setzt `Waiting` mit dem Grund `tonight`. Damit gelten
    Neustart, Anhalten, „Jetzt bauen“ und die Anzeige am Handy wie bei jeder Pause. Es beginnt genau einmal, denn mit dem
    Start ist die Pause vorbei. Das geht beim Bestätigen des Bilds und bei jedem angehaltenen Bau.
  - **Wer verschläft, wird gefragt.** Zwei Stunden nach der Zeit beginnt nichts mehr von selbst (`Journey::oversleep`).
    Dann steht „Mein Produkt“ unter „Wartet auf dich“, mit „Jetzt bauen“ und „Auf später verschieben“. Zwei Stunden,
    damit es noch losgeht, wenn im Projekt gerade jemand anders fertig wird.
  - **Der Rechner bleibt bis dahin wach** (`Journey::awaits_start`), mit denselben Regeln wie beim Arbeiten: nicht auf
    Akku, nicht bei zugeklapptem Deckel, abschaltbar. ADR-0116 lässt ihn in der Pause an einer Nutzungsgrenze schlafen.
    Hier hat der Mensch die Zeit selbst gewählt. Das gilt auch in der Pause bis zur Arbeitszeit, bis das Produkt fertig ist.
  - **Arbeitszeiten gelten je Produkt** (`Journey::hours`), auch über Mitternacht. Gefragt wird vor jedem Schritt, ein
    laufender wird fertig. Bauen, Wünsche und Pflege warten bis zum nächsten Beginn, das Produktbild nicht, denn darauf
    wartet der Mensch. „Jetzt weiter“ und „Vorführen“ heben sie bis zum nächsten Beginn auf. Verschläft der Rechner eine
    Nacht, geht es in der nächsten weiter, nie mitten am Tag.
  - **Die Uhr an der Wand zählt.** Der Kern rechnet die Uhrzeit beim Vormerken in einen Zeitpunkt um. Gibt es sie in der
    Nacht der Zeitumstellung doppelt, gilt das erste Mal, fehlt sie, geht es kurz danach los.
  - **Lieber jetzt ablehnen:** Darf der Agent mit seiner Anmeldung nicht ohne Aufsicht arbeiten (ADR-0081) oder ist das
    Budget schon verbraucht, sagt die App das beim Vormerken.
- **Grenzen:**
  - Ohne Arbeitszeiten hat ein vorgemerkter Bau kein Ende. Ist er am Morgen nicht fertig, baut er weiter.
  - DEVwerft weckt keinen schlafenden Rechner.
  - Reist der Rechner nach dem Vormerken in eine andere Zeitzone, bleibt es beim alten Zeitpunkt.
  - Eine ältere Begleiter-App kennt die neuen Zustände nicht und zeigt dafür keinen Satz.
  - Vormerken geht nur am Rechner. Das Handy zeigt es, kann sofort beginnen und anhalten.
  - Ein wirklich schlafender Rechner ist nicht geprüft, nur eine App, die zur vorgemerkten Zeit aus war.
- **Folgen:** Wer den Weg auf ausdrücklichen Wunsch sofort weitergehen lässt, nimmt `Journey::resume_now`. Nach einer
  beantworteten Frage genügt `resume`, dann gelten die Arbeitszeiten.
