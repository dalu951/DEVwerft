# ADR-0123: Zufällige Testfehler von echten trennen

## Status
Angenommen (31.12.2026), ergänzt ADR-0025 und ADR-0088

## Kontext
Der CI-Wächter (ADR-0025) startete bei roter CI sofort einen Agenten. Dass der Fehler auch Zufall sein
kann, stand nur als Hinweis im Auftrag. Eine Untersuchung von
[1.960 Java-Projekten](https://arxiv.org/html/2602.02307v1) fand bei 67,7 % der wiederholten Läufe ohne
Änderung am Code ein anderes Ergebnis. Das gilt für Läufe, die jemand wiederholt hat, nicht für alle
roten. Es reicht aber, um vor dem Reparieren einmal nachzusehen: Der Agent kostet Kontingent und ändert
im schlimmsten Fall Code, der in Ordnung war. Neu starten kann DEVwerft die CI seit ADR-0088, bisher nur
von Hand.

## Entscheidung
- **Erst neu starten, dann reparieren.** Ist „Rote CI selbst reparieren“ an, startet der Wächter die roten
  Prüfungen einmal neu. Wird derselbe Stand grün, war es Zufall, und kein Agent beginnt. Bleibt er rot,
  läuft die Reparatur wie bisher, und der Agent erfährt, dass der Fehler zweimal auftrat.
- **Höchstens ein Neustart je Stand.** Er wird festgehalten, bevor der Dienst gefragt wird, und bleibt es
  auch, wenn der Stand grün und später wieder rot wird. Ein Neustart von Hand zählt mit.
- **Wann das zweite Ergebnis feststeht:** wenn die Prüfungen sichtbar liefen oder eine neue Kennung haben.
  Zeigt der Dienst fünf Minuten lang nur den alten Stand, beginnt die Reparatur. Laufen vor dem Neustart
  noch andere Prüfungen, wartet der Wächter höchstens 30 Minuten auf sie, denn GitHub startet nur
  beendete Läufe neu.
- **Ein Neustart liefert nichts aus.** Von selbst startet der Wächter nicht neu, wenn der Name einer
  betroffenen Prüfung nach Ausliefern klingt oder der Branch beim Dienst schon weiter ist. Gitea und
  Forgejo führen womöglich den ganzen Lauf aus, dort zählen alle Prüfungen. Bitbucket Cloud startet eine
  ganze Pipeline und nennt ihre Schritte nicht, dort bleibt der Hauptbranch außen vor. In all diesen
  Fällen, bei Bitbucket Data Center und ohne Schreibrecht für die CI bleibt es beim bisherigen Weg.
- **Wackelige Tests merken.** `ciwatch::wobble` liest die Namen gescheiterter Tests aus dem Protokoll
  (cargo test, nextest, pytest, go test, Vitest, Jest, TAP, node --test). Ist keiner zu erkennen oder
  scheitern mehr als fünf, zählt die Prüfung selbst. Es zählt jedes Mal, wenn ein Stand ohne Änderung von
  Rot auf Grün wechselt, auch nach einem Neustart auf der Seite des Dienstes. Nach 90 Tagen Ruhe
  vergisst DEVwerft einen Test.
- **Ab dem dritten Mal ein Vorschlag.** Die CI-Karte bietet „Test reparieren lassen“ an. Von selbst
  beginnt das nicht. Der Agent soll die Ursache beseitigen, ohne Wiederholungen, längere Wartezeiten oder
  Abschalten.
- **Kein Test wird abgeschaltet.** Anders als in ADR-0083 bleibt es hier nicht beim Hinweis: Fehlt nach
  der Reparatur eines wackeligen Tests ein Test oder ist einer abgeschaltet, wird nichts committet.
- Solange das zweite Ergebnis aussteht, meldet „Wartet auf dich“ nichts, und Automationen für rote CI
  warten ebenfalls.
- Gespeichert wird in `ci-wackelig.json` im Konfigordner, mit höchstens 3.000 Zeichen Protokoll je Prüfung
  und nur auf diesem Rechner.

## Verworfen
- **Mehrmals neu starten:** deckt mehr Zufall auf, kostet aber Rechenzeit beim Dienst und verzögert echte
  Reparaturen.
- **Wackelige Tests in Quarantäne stellen:** Danach prüft sie niemand mehr.
- **Den Test von selbst reparieren:** Die CI ist dann grün. Kontingent dafür gibt der Mensch frei.

## Folgen
- Eine echte Reparatur beginnt um die Dauer eines CI-Laufs später. „Jetzt reparieren“ überspringt das.
- Jeder rote Stand kostet einen weiteren Teillauf beim Dienst.
- Das Token braucht zum Neustarten Schreibrecht (GitHub: Actions write).
- Entfernte Tests erkennt DEVwerft wie in ADR-0083 nur in Rust, JavaScript, TypeScript, Python und Go.
- Zwei verschiedene Zufälle hintereinander sehen aus wie ein echter Fehler. Dann beginnt die Reparatur.
