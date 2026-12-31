# ADR-0148: Speicherplatz zeigen und aufräumen

## Status
Angenommen (31.12.2026), ergänzt ADR-0069 und ADR-0076

## Kontext
DEVwerft legt außerhalb der Projekte vieles ab: Arbeitskopien mit eigenen Paketen, lokale Modelle, einen
Browser für den Probelauf, Paket-Zwischenspeicher der Agenten, Kopien der Produktdaten, Verlauf. Das
wächst unbemerkt. Den freien Platz prüfte die App nur vor dem Einrichten von Werkzeugen und Modellen, den
belegten zeigte sie nur für die Arbeitskopien eines einzelnen Projekts. Läuft die Festplatte mitten in
einem Bau voll, scheitert er mit einer Meldung, die Einsteiger nicht einordnen können.

## Entscheidung
- **Übersicht unter „Sicherung“.** `space::Places::survey` misst je Bereich, was belegt ist und was davon
  weg kann. Jede Datei zählt einmal. Was in keinen Bereich fällt, steht unter „Übriges“, damit die Summe
  stimmt. Projektordner zählen nicht mit: Sie gehören dem Menschen.
- **Von selbst gehen nur alte Pakete in ruhenden Arbeitskopien.** Drei Minuten nach dem Start und dann alle
  sechs Stunden sieht die App nach, bei wenig Platz stündlich. Eine Kopie ruht, wenn seit 14 Tagen (bei
  wenig Platz seit zwei) keine Datei geändert, nichts eingespielt und der Branch nicht bewegt wurde, dort
  weder Agent noch Einrichtung läuft und auf ihren Ports nichts antwortet.
- **Nur nachweislich Wiederherstellbares:** `node_modules` neben einer `package.json`, eine
  Python-Umgebung neben einer Paketliste, `target` mit `CACHEDIR.TAG` und reine Zwischenspeicher. `dist`,
  `build` und `vendor` gehen weiterhin nur auf Klick, weil dort auch Eigenes liegen kann. Versioniertes und
  mitgenommene Dateien bleiben immer.
- **Alles andere nur nach Klick,** mit Rückfrage bei Browser, Paketen der Agenten und Kopien der Einträge.
  Von den Einträgen bleiben gemerkte Stände (`Vault::hold`), die drei neuesten Kopien und je Form der
  Datenbank die neueste. Ganze Arbeitskopien löscht dieser Bereich nie. Für Modelle, Spracherkennung und
  Verlauf verweist er dorthin, wo sie sich entfernen lassen.
- **Warnung vor dem Bau.** Sind auf dem Laufwerk des Projekts oder der App weniger als 5 GB frei, steht das
  in „Mein Produkt“, „Projektleitung“ und bei parallelen Agenten. Sie hält nichts auf.
- **Verweise werden nie verfolgt,** weder beim Messen noch beim Löschen. Agenten schreiben in Arbeitskopien
  und Zwischenspeicher, ein Verweis dort kann überallhin zeigen.
- **Erst beiseite, dann löschen.** `space::discard` benennt die Ordner um und löscht sie danach. Ein Agent,
  der im selben Moment beginnt, findet keine halben Pakete vor. Reste nach einem Absturz räumt der nächste
  Durchgang weg.
- Das selbsttätige Aufräumen lässt sich ausschalten (`speicherplatz.json` im Konfigordner).

Dabei fiel ein Fehler auf: `Repo::tracks` erkannte Ordner mit `/` am Ende nicht. „Platz freigeben“ hätte in
einer Arbeitskopie deshalb auch Dateien gelöscht, die trotz `.gitignore` versioniert sind. Das ist behoben.

## Verworfen
- **Auch Pakete im Projektordner löschen:** bringt am meisten, greift aber in die Arbeit des Menschen ein.
- **Fertige Arbeitskopien von selbst entfernen:** Ob sie noch jemand braucht, weiß nur der Mensch.
- **Den Bau bei wenig Platz anhalten:** Die Schätzung ist grob, viele Schritte brauchen kaum Platz.

## Folgen
- Neuer Code, der im Datenordner Großes ablegt, bekommt einen Bereich in `space::Kind`.
- Wer nach einer Pause in einer aufgeräumten Kopie weiterarbeitet, wartet einmal auf die Pakete und braucht
  dafür Internet. Ist eine Einrichtung eingestellt, läuft sie vorher erneut.
- Dateien, die sich mehrere Ordner teilen (pnpm), zählt nur Linux und macOS einmal. Der frei gewordene
  Platz kann dann kleiner sein als angezeigt.
- Einen selbst gewählten Sicherungsordner misst die Übersicht nicht mit. Seine Größe steht je Projekt
  darüber.
