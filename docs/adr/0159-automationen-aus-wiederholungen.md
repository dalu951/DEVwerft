# ADR-0159: Automationen aus Wiederholungen vorschlagen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0062, ADR-0066 und ADR-0077
- **Kontext:** Wer jeden Montag denselben Bericht in Auftrag gibt, könnte ihn automatisieren, muss aber selbst
  darauf kommen. Der Verlauf weiß es längst, nur sah niemand nach.
- **Entscheidung:**
  - **Gezählt werden Tage, nicht Male.** Derselbe Auftrag an mindestens drei Tagen in einem Projekt, höchstens 100
    Tage zurück. Die Gewohnheit muss noch leben: Das letzte Mal liegt höchstens zwei übliche Abstände zurück,
    mindestens aber zwei Wochen.
  - **Verglichen werden Wörter,** auf dem Gerät und ohne Agenten (`automation::suggest::similar`). Beugung, Füllwörter
    und wenige gleichbedeutende Verben zählen nicht. Ein Auftrag darf ausführlicher sein als der andere. Hat
    aber jeder ein Wort, das dem anderen fehlt, sind es zwei: „Seite für Kontakt“ und „Seite für Impressum“. Zahlen
    und Verneinungen trennen immer. Im Zweifel kommt kein Vorschlag, denn ein falscher nervt mehr, als ein
    fehlender schadet.
  - **Nur, was für sich steht.** Es zählt der erste Auftrag einer Sitzung oder das Ziel eines Ablaufs. Aufträge mit
    Anhang, aus einem Issue oder aus der Roadmap und Schritte aus „Mein Produkt“ bleiben außen vor.
  - **Der Zeitplan kommt aus den Zeiten,** zu denen der Mensch den Auftrag gab: monatlich, am häufigsten Wochentag,
    montags bis freitags oder täglich. ADR-0121 verbietet, eine Uhrzeit zu raten. Diese hier ist abgelesen und steht
    vor dem Speichern sichtbar im Formular.
  - **Vorschlag statt Automation.** Er öffnet das ausgefüllte Formular. Die Freiheitsstufe ist „Nur lesen“, und wie
    jede neue Automation bleibt auch diese aus, bis der Mensch sie einschaltet.
  - **Höchstens einer in der Woche,** über alle Projekte. Was abgelehnt oder übernommen ist, kommt nicht wieder, auch
    nicht in ähnlichen Worten. Ohne Antwort gilt ein Vorschlag nach vier Wochen als abgelehnt. Gibt es schon
    eine passende Automation, kommt keiner.
  - **Der Wortlaut bleibt im Verlauf.** `automation-vorschlaege.json` enthält Verweise, Zeiten und Stichwörter. Löscht
    der Mensch die Einträge, verschwindet auch der Vorschlag.
  - **Kein Klingeln.** In „Wartet auf dich“ steht er mit der eigenen Art `Tip`, ohne Mitteilung am Rechner oder Handy.
    „Erledigt“ räumt ihn nur dort weg, abgelehnt wird er bei den Automationen. Unter „Mitteilungen“ lässt sich die
    Suche ganz abschalten.
- **Verworfen:**
  - *Einen Agenten vergleichen lassen:* fände mehr, kostet aber Kontingent und schickt den Verlauf an einen Anbieter.
  - *Ein Sprachmodell auf dem Gerät:* ein großer Download für einen Hinweis in der Woche.
  - *Eigene Spalte im Verzeichnis des Verlaufs:* Der Titel genügt als Vorauswahl, gelesen werden nur die Einträge, die
    sich danach ähneln.
- **Grenzen:**
  - Ganz andere Worte für dieselbe Sache erkennt der Vergleich nicht, ebenso wenig Tippfehler. Dasselbe gilt für Aufträge mit
    wechselndem Datum wie „Bericht für KW 51“.
  - Nachfragen in einer laufenden Sitzung zählen nicht, denn zu ihnen steht keine Uhrzeit im Verlauf.
  - Aufträge an parallele Agenten zählen nicht. Ihr Verlauf gehört zur Arbeitskopie und verschwindet mit ihr.
  - Was abgelehnt ist, steht nicht in der Sicherung der App-Daten. Auf einem neuen Rechner kann es noch einmal kommen.
