# ADR-0152: Automationen beginnen nach einer Nutzungsgrenze einmal neu

- **Status:** angenommen (2026-12-31), ergänzt ADR-0077, ADR-0079 und ADR-0139
- **Kontext:** Stieß eine Automation an die Nutzungsgrenze ihres Agenten, war der Lauf gescheitert. War das
  Kontingent am Montag um acht leer, fiel der Wochenbericht aus, auch wenn es um neun wieder frei war.
  Sitzungen, Abläufe (ADR-0079) und Pins (ADR-0117) gehen danach weiter.
- **Entscheidung:**
  - **Ohne Klick, genau einmal.** Wer eine Automation einschaltet, will ihr Ergebnis. Eine Minute nach dem Ende
    der Grenze beginnt der Lauf neu, ohne bekannte Zeit nach einer Stunde (`history::restart_at`). Stößt er
    wieder an die Grenze, ist er gescheitert. „Doch nicht“ sagt ab, Ausschalten und ein anderer Auslöser auch.
  - **Der nächste Termin geht vor.** Liegt er vor dem Ende der Grenze, wird nichts vorgemerkt. War der Rechner so
    lange aus, dass inzwischen ein Termin fällig ist, ersetzt er die Wiederholung.
  - **Die Vormerkung steht an der Automation** (`automation::again`), nicht in `PlannedStore`, aus demselben Grund
    wie bei den Pins: Lauf und Vormerkung ändern sich in einem Schreibvorgang. Sie verschwindet, wenn die
    Wiederholung vergeben wird. Stürzt die App danach ab, gilt der Lauf als unterbrochen.
  - **Der Anlass kommt mit.** Ein Ereignis zählt nur einmal, der Dienst nennt es also nicht noch einmal. Seine
    schon bereinigten Texte liegen deshalb bis zur Wiederholung dabei, so gekürzt, wie der Auftrag sie braucht.
    Die Ursache bleibt dieselbe, damit gelten auch dieselben Sperren für fremde Texte.
  - **Neue Ereignisse warten,** bis die Wiederholung begonnen hat. Sie stießen an dieselbe Grenze. Weil sich
    ihr Stand nicht bewegt, gehen sie nicht verloren und werden danach ein Lauf.
  - **Von vorn, in neuer Kopie.** Halb Geschriebenes bleibt in der Arbeitskopie des ersten Laufs. Der neue baut
    nicht darauf auf, denn niemand hat es geprüft.
  - **Grenzen gelten weiter.** Budget, Vertrauensprüfung und Anmeldung prüft DEVwerft vor dem Vergeben noch
    einmal. Ein Hindernis verbraucht den Versuch nicht. Nur zu den Läufen von heute zählt die Wiederholung
    nicht: Sonst käme sie bei einem erlaubten Lauf am Tag nie dran.
  - **Vertagt heißt nicht gescheitert.** Der erste Lauf hat den Zustand `Postponed`. Er steht nicht in „Wartet auf
    dich“ und zählt im Wochenüberblick nicht. Nach zwölf Stunden ohne Start gilt er doch als gescheitert, und
    der Mensch erfährt es.
- **Verworfen:**
  - *In der angefangenen Kopie weiterarbeiten:* spart etwas Kontingent, mischt aber ungeprüfte Reste mit neuer Arbeit.
  - *Nach jedem Fehler wiederholen:* bleibt verworfen (ADR-0077). Eine Grenze hat ein Ende, ein Fehler nicht.
  - *Eigener Schalter:* Absagen je Fall genügt, und das Budget begrenzt die Kosten.
- **Grenzen:**
  - Rechner und DEVwerft müssen laufen. Eigens wach bleibt der Rechner dafür nicht.
  - Ein Probelauf wiederholt sich nicht, davor sitzt der Mensch.
  - Kam die Grenze erst beim Nachbessern, ist die Arbeit schon da. Der Lauf endet dann wie bisher als fertig und nennt
    die roten Prüfungen.
  - Bei einer Grenze über mehrere Tage sieht DEVwerft je Blick nur die jüngsten Ereignisse (ADR-0077, ADR-0139).
