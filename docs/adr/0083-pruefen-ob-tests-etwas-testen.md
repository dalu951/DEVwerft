# ADR-0083: Prüfen, ob Tests wirklich etwas testen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0012, ADR-0077 und ADR-0080
- **Kontext:** „Alle Tests grün“ ist in DEVwerft das wichtigste Zeichen für fertige Arbeit. Ein Agent
  kommt aber auch zu Grün, indem er einen Test löscht, überspringt oder so schreibt, dass er nichts
  bemerkt. Bisher fiel das nur im Review durch ein Modell auf. Wie viel Abdeckung oder eingebaute
  Fehler über die Güte von Tests sagen, ist umstritten: arXiv 2612.22284 beschreibt Tests mit voller
  Abdeckung, die keinen Fehler erkannten, arXiv 2607.22880 fand nur einen schwachen Zusammenhang.
- **Entscheidung:**
  - **Hinweis statt Sperre:** Kein Lauf hält deswegen an. Manchmal fällt ein Test zu Recht weg, und
    nicht jeder eingebaute Fehler macht einen Unterschied. Der Agent wird einmal gefragt, was dann
    bleibt, sieht der Mensch.
  - **Verlorene Tests (`proof::watch`):** DEVwerft vergleicht die Testfälle vorher und nachher, ohne
    Modell und ohne etwas auszuführen: entfernt, übersprungen, „nur dieser läuft“. Umbenannte Tests
    zählen als dieselben, wenn ihr Inhalt zu mindestens 60 % gleich ist. Dazu kommt „0 Tests gelaufen“
    aus der Ausgabe eines grünen Testlaufs. Das gilt in „Feature bauen“, „Mein Produkt“, bei der
    CI-Reparatur, in Automationen, nach freien Sitzungen und unter „Prüfen“. In „Feature bauen“ zählen
    auch die Tests, die der Agent im Schritt „Tests zuerst“ selbst geschrieben hat.
  - **Eingebaute Fehler (`proof::prove`) nur auf Wunsch:** Kleine Änderungen (`<` wird `>=`, `true`
    wird `false`) kommen nacheinander in geänderte Zeilen, dann laufen die Tests. Höchstens 40 Stück,
    reihum aus allen Dateien, mit Zeitgrenze. Zeilen, die kein Test ausführt, stehen als Lücke im
    Ergebnis und kosten keine Läufe.
  - **Nie im Projekt:** Die Fehler gibt es nur in einer Kopie im Datenordner der App (`git::replay`,
    wie bei der Fehlersuche). Geschrieben wird nur dorthin, auch nicht über Verweise hinaus. Es gibt
    im Projekt also nichts zurückzunehmen, auch nicht nach einem Absturz. Den Rest der Kopie räumt
    der nächste Start weg.
  - **Nichts nachinstallieren:** Die Abdeckung kommt von dem, was da ist (Node, Vitest, Jest, Go,
    coverage.py, cargo-llvm-cov). Fehlt es, entfällt sie, und die Fehler werden trotzdem probiert.
  - **Vertrauen und Abschottung:** Es gilt `trust::check`, alle Programme laufen über
    `sandbox::command` mit Zeitlimit und lassen sich anhalten.
  - **Überlebende gehen zurück:** Unbemerkte Fehler und Lücken werden ein Auftrag an den Agenten, in
    „Feature bauen“ von selbst und einmal, sonst auf Klick. Er darf einen Fund ausdrücklich stehen
    lassen, damit keine künstlichen Tests entstehen.
- **Verworfen:**
  - *Stryker, cargo-mutants, mutmut:* je Sprache ein weiteres Paket im Projekt des Nutzers, eigene
    Einstellungen und oft Läufe von Stunden. Für einen Hinweis zu geänderten Zeilen reicht wenig Code.
  - *Fehler im Projektordner einbauen und zurücknehmen:* Ein Absturz ließe sie dort zurück.
  - *Feste Grenze für Abdeckung:* belohnt Tests, die Code nur ausführen.
  - *Ein Modell bewerten lassen:* kostet Geld und irrt sich in dieselbe Richtung wie der Autor.
- **Grenzen:**
  - Testfälle erkennt DEVwerft in Rust, JavaScript, TypeScript, Python und Go. In anderen Sprachen
    fällt nur eine ganz gelöschte Testdatei auf.
  - Nicht erkannt werden Tests, die eine Einstellung ausschließt, die nur unter Bedingungen
    übersprungen werden oder deren Prüfungen abgeschwächt wurden. Für das Letzte gibt es die Fehler.
  - Tests, die `.git`, nicht versionierte Dateien wie `.env` oder einen freien Port brauchen, können
    in der Kopie scheitern. Dann sagt die Probe das und urteilt nicht.
  - Wackelige Tests können einen Fehler zu Unrecht als bemerkt zählen. Manche Fehler sind gleichwertig.
  - Die Kopie übersetzt Rust-Projekte beim ersten Mal ganz neu. Das zählt in die Zeitgrenze.
  - „Mein Produkt“ meldet verlorene Tests, baut aber keine Fehler ein.
