# ADR-0112: Festgefahrene Schritte anders angehen statt noch einmal gleich

- **Status:** angenommen (2026-12-27), ergänzt ADR-0039, ADR-0079 und ADR-0111
- **Kontext:** Scheiterte ein Schritt in „Mein Produkt“, bekam derselbe Agent bis zu dreimal fast denselben Auftrag,
  nur ergänzt um die letzte Fehlermeldung. Danach stand die Nutzerin vor einem leeren Feld „Hast du einen Tipp?“. Wer
  nicht programmiert, hat an dieser Stelle selten einen.
- **Optionen:** mehr Versuche (kostet mehr und wiederholt den Fehler) · sofort einen anderen Agenten nehmen (gibt das
  Projekt ohne Frage an einen weiteren Anbieter, und viele haben nur einen) · sofort fragen (hält für Dinge an, die
  sich allein lösen lassen) · eine Leiter, auf der jede Stufe etwas anderes tut
- **Entscheidung:**
  - **Jeder Versuch geht anders vor** (`journey::struggle`, `journey::rescue`). Nach dem ersten Fehlschlag sucht der
    Agent die Ursache, ohne etwas zu ändern, und sieht dabei auch die verworfene Änderung. Mit diesem Befund wird neu
    gebaut. Nach dem zweiten zerlegt er den Schritt in zwei bis vier kleinere, die nacheinander kommen.
  - **Lässt sich der Schritt nicht zerlegen,** übernimmt ein anderer Agent, falls das erlaubt ist. Sonst versucht es
    der eigene ein letztes Mal auf dem einfachsten Weg.
  - **Ein Teil wird nicht noch einmal zerlegt.** Sonst nähme es kein Ende. Die übrigen Teile warten auf ihn, damit ein
    gescheiterter nicht auch noch sie kosten lässt. Das Ganze bleibt im Plan als Sammelpunkt stehen, seine
    Abnahme gilt für den letzten Teil.
  - **Ein anderer Agent nur mit Erlaubnis.** Voreingestellt ist „Frag mich“. Dauerhaft erlauben lässt es sich vor dem
    Bau und später beim Produkt. Der Klick am Halt gilt nur für die Schritte, die dort gerade hängen. An beiden Stellen
    steht, dass dieser Agent das Projekt zu sehen bekommt. Er läuft mit denselben Regeln wie der eigene: Einrichtung,
    Abschottung, Budget und was sein Konto ohne Aufsicht erlaubt.
  - **Fällt die Vertretung aus** (abgemeldet, Nutzungsgrenze), macht der eigene Agent weiter. Das zählt nicht als
    gescheiterter Versuch.
  - **Gefragt wird zuletzt, und dann mit zwei Vorschlägen.** Jeder sagt, was man bekommt und worauf man verzichtet.
    Der erste ist ausgewählt, ein eigener Tipp geht weiter, Weglassen auch. Kann der Agent keine nennen, stehen zwei
    allgemeine da.
  - **Jede Stufe ist ein eigener Schritt.** Davor wird gespeichert, und Budget und Grenze des Produkts werden geprüft.
    Nach einem Neustart geht es genau dort weiter.
  - **Auch Nachbesserungen in der Endkontrolle** erfahren jetzt, warum die vorige gescheitert ist.
- **Grenzen:** Geprüft mit nachgebauten Agenten, nicht mit einem echten Modell. Wie oft Zerlegen in der Praxis hilft, ist
  offen. Ursache, Zerlegen und Vorschläge sind zusätzliche Aufträge, ein festgefahrener Schritt kostet also etwas mehr
  als bisher, bevor gefragt wird. Teile zählen in der Schätzung wie ganze Schritte, und was eine Vertretung kostet, fließt
  in das ein, was die App über den eigenen Agenten lernt (ADR-0111). Übergeben geht nur am Rechner, am Handy stehen die
  Vorschläge und der Tipp.
- **Folgen:** Wer `Crew` umsetzt, liefert `diagnose`, `split` und `advise`. Neue Stufen kommen in `Move`, mit eigenem
  Schritt, nie als Schleife innerhalb eines Schritts.
