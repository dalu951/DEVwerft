# ADR-0120: An der Nutzungsgrenze baut ein anderer Agent weiter

- **Status:** angenommen (2026-12-31), ergänzt ADR-0079, ADR-0081 und ADR-0112
- **Kontext:** Erreichte der Agent in „Mein Produkt“ seine Nutzungsgrenze, wartete der Weg, oft Stunden. Einen zweiten
  Agenten gab es nur für festgefahrene Schritte (ADR-0112). Wer zwei eingerichtet hat, wartete trotzdem.
- **Optionen:** immer von selbst wechseln (gibt das Projekt ohne Frage an einen weiteren Anbieter und kann Geld kosten) ·
  jedes Mal fragen (nachts ist niemand da) · eine zweite, eigene Einstellung (zwei Fragen nach derselben Erlaubnis) ·
  die vorhandene Vertretung auch an der Grenze nehmen
- **Entscheidung:**
  - **Eine Erlaubnis für beides.** `Journey.helper` gilt für festgefahrene Schritte und für die Nutzungsgrenze. Der Text
    der Einstellung nennt beides.
  - **Die Vertretung macht ganze Schritte** (`journey::cover`): Planen, Bauen, Prüfen, Reparieren, Feinschliff. Vor jedem
    Schritt wird neu eingeteilt. Ist der eigene Agent wieder frei, macht er den nächsten. Mitten im Schritt wechselt
    niemand zurück.
  - **Geprüftes bleibt.** Eine angefangene Aufgabe geht am letzten geprüften Schritt weiter. Die Unterhaltung des
    anderen Agenten fällt weg, Ziel und Plan stehen im Auftrag. Der Entwurf merkt sich dafür, wer daran gearbeitet hat.
  - **Können beide nicht,** wartet der Weg auf den früheren Zeitpunkt. Nennt ein Agent keine Zeit, gelten die bisherigen
    Abstände von 5 bis 60 Minuten, je Agent gezählt. Auch nach einem Neustart wird nicht vorzeitig probiert, erst
    „Jetzt weiter“ vergisst die Grenzen.
  - **Fehlt der Vertretung etwas anderes,** etwa die Anmeldung, wartet der Weg auf den eigenen Agenten, statt anzuhalten.
    Die Wartekarte nennt den Grund.
  - **Ohne Vertretung schlägt die Wartekarte eine vor.** Dort steht, wie dieser Agent abrechnet, ob er ohne Aufsicht
    arbeiten darf und dass die Erlaubnis weiter gilt.
  - **Dieselben Regeln wie immer:** Einrichtung, Abschottung, Budget, Grenze des Produkts und Anmelderegeln.
- **Grenzen:**
  - Geprüft mit nachgebauten Agenten, nicht mit echten Konten.
  - Meldet ein Anbieter nur Überlastung, zählt das wie bisher als Nutzungsgrenze. Auch dann springt die Vertretung ein.
  - Was sie kostet, fließt in das ein, was die App über den eigenen Agenten lernt (ADR-0111).
  - Verlangt die Anmeldung des eigenen Agenten Aufsicht, hält der Weg nach einer Pause wie bisher an und fragt.
  - Vorschlagen und erlauben geht nur am Rechner. Freie Sitzungen, „Feature bauen“, Pins und Automationen wechseln den
    Agenten nicht von selbst.
- **Folgen:** Wer in `journey` einen Agenten startet, nimmt `Workshop::hire` mit `Journey::cover`, nie direkt
  `Supplies::agent`. Sonst wartet dieser Schritt trotz Vertretung.
