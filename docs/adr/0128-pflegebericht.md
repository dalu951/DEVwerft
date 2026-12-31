# ADR-0128: Ein Pflegebericht in einfachen Worten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0027 und ADR-0063
- **Kontext:** Die tägliche Pflege in „Mein Produkt“ hinterließ nur eine Zeile im Verlauf. Sicherheitslücken, für die es
  noch keine Korrektur gibt, überging die Endkontrolle still, und danach stand dort sogar „alles sicher und aktuell“.
  Wer nicht programmiert, prüft selten selbst nach. Umso genauer muss die App sagen, was sie weiß und was nicht.
- **Optionen:** den Agenten einen Bericht schreiben lassen (kostet täglich und kann Falsches behaupten) · Lücken ohne
  Korrektur als Befund melden (hielte auf oder ließe Agenten vergeblich arbeiten) · den Bericht aus dem bauen, was die
  Endkontrolle ohnehin herausfindet
- **Entscheidung:**
  - **`journey::CareReport` entsteht am Ende jeder bestandenen Endkontrolle,** ohne Agent und ohne eigene Abfragen. Der
    Kern liefert nur Angaben (`Inspection::facts`), die Sätze schreibt die Oberfläche (`src/lib/careReport.ts`) auf
    Deutsch und Englisch.
  - **Drei Teile: noch offen, erneuert, geprüft.** Geprüftes steht nur da, wenn es wirklich stattfand. Zu jedem offenen
    Punkt steht, was er bedeutet und ob man etwas tun muss.
  - **Lücken ohne Korrektur** stehen im Bericht (`Gap`), nie als `Problem`. Sie halten nicht auf und kosten keinen
    Agenten. Mehrere Funde zum selben Baustein werden zu einem Punkt.
  - **Eine Lücke verschwindet erst, wenn ein Abgleich sie nicht mehr findet.** Ohne Netz bleibt stehen, was bekannt war.
  - **Erneuert** ist, was in den Sperrdateien anders ist als beim Stand des vorigen Berichts. So zählt jede Quelle:
    Pflege, Reparatur und Agent, auch nach einem Neustart. Das Letzte bleibt mit seinem Datum stehen, damit es auch
    sieht, wer nicht täglich nachschaut.
  - **„Alles sicher und aktuell“** steht im Verlauf nur noch, wenn nichts offen ist. Sonst heißt es `CareOpen`.
- **Grenzen:** Ob eine Lücke das Produkt wirklich trifft, weiß der Bericht nicht und sagt das. Die Beschreibung der
  Datenbank ist fremder, englischer Fachtext; sie ist nur verlinkt. Geht das Produkt zu einem früheren Stand zurück,
  fehlt der Bericht bis zur nächsten Prüfung. Das Handy zeigt den Verlaufseintrag, nicht den Bericht. Bleibt ein Teil
  beim Aktualisieren zurück, weil auf dem Rechner ein Werkzeug fehlt, während ein anderer gelingt, nennt der Bericht das
  noch nicht.
- **Folgen:** Wer der Endkontrolle eine Prüfung hinzufügt, ergänzt `Facts` und einen Satz in `careReport.ts`.
