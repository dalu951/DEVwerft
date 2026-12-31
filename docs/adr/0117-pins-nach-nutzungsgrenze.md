# ADR-0117: Pins machen nach einer Nutzungsgrenze von selbst weiter

- **Status:** angenommen (2026-12-31), ergänzt ADR-0079 und ADR-0110
- **Kontext:** Zehn Pins verbrauchen ein Abo schnell. An der Nutzungsgrenze ruhten bisher alle, bis der Mensch
  „Alle fortsetzen“ klickte, oft Stunden nach dem Ende der Grenze. Sitzungen und Abläufe lassen sich seit
  ADR-0079 vormerken, Pins nicht.
- **Entscheidung:**
  - **Ohne Klick:** Wer der Leitung Arbeit gibt, will sie fertig sehen. Pins merken sich deshalb von selbst vor,
    eine Minute nach dem Ende der Grenze oder, ohne bekannte Zeit, in einer Stunde. Auch wer noch auf einen
    Platz wartete, ruht bis dahin. Abschalten lässt es sich je Projekt („Nach einer Nutzungsgrenze von selbst
    weitermachen“), absagen je Pin („Doch nicht“) oder mit „Alles anhalten“.
  - **Je Pin einmal:** Stößt ein Pin danach wieder an eine Grenze, entscheidet der Mensch. Setzt er ihn fort,
    gilt die Zusage von neuem. Wer beim Aufwachen gar nicht erst startete, hat seinen Versuch noch.
  - **Die Zeit steht am Pin** (`Thread::again`), nicht in `PlannedStore`. Zustand und Vormerkung ändern sich so in
    einem Schritt unter derselben Sperre. Mit zwei Dateien ginge bei einem Absturz dazwischen ein Pin verloren oder
    liefe doppelt. Gelöscht wird sie erst, wenn der Pin wirklich startet. Endet die App vorher, wacht er beim
    nächsten Mal auf. Die Regeln für Zeiten teilen sich beide (`history::planned`).
  - **Ohne Aufsicht:** Aufgewachte Pins laufen mit `BudgetRule::Strict` und `Watch::Alone`. Erlaubt die Anmeldung das
    nicht, sagt DEVwerft es gleich an der Grenze und merkt nichts vor. Vor dem Aufwachen prüft es noch einmal, ohne
    den Versuch zu verbrauchen.
  - **Nicht zu spät:** War die App mehr als zwölf Stunden über die Zeit aus, startet nichts, und „Wartet auf dich“
    erinnert daran.
  - **Ruhe heißt nicht fertig:** Ruhen alle offenen Pins, steht nichts in „Wartet auf dich“, und die Leitung fasst
    nicht nach, sie stieße an dieselbe Grenze. Hängt daneben ein Pin, erfährt es der Mensch wie bisher.
  - **Selbstprüfung zählt erst, wenn sie durch ist:** Brach sie an der Grenze ab, galt sie bisher als erledigt,
    und der Pin hätte seine Arbeit ungeprüft übernommen.
- **Geprüft** in der gebauten App unter Linux mit einem nachgebauten Agenten: zehn Pins und ein wartender an der
  Grenze, einmal mit Ablauf in Echtzeit, einmal mit Neustart dazwischen. Alle liefen genau einmal wieder an.
- **Verworfen:**
  - *Nur auf Klick wie in ADR-0079:* Bei zehn Pins und einer Leitung, die selbst arbeitet, ist der Klick gerade das,
    was fehlt. Der Schalter lässt die Wahl.
  - *Beliebig oft weitermachen:* könnte über Tage Kontingent verbrauchen, ohne dass jemand hinsieht.
- **Grenzen:**
  - Die App muss zur Zeit laufen. Das geschlossene Fenster genügt, wenn sie im Infobereich weiterläuft.
  - Pins, die mitten in der Arbeit vom Ende der App getroffen werden, warten weiter auf „Alle fortsetzen“.
  - Stößt die Leitung selbst an die Grenze, bleibt die Nachricht unbeantwortet. Der Mensch schickt sie später neu.
  - Am Handy sieht man nicht, dass Pins ruhen.
