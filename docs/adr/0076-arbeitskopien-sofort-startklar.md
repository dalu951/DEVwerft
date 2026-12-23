# ADR-0076: Arbeitskopien sofort startklar

- **Status:** angenommen (2026-12-23), ergänzt ADR-0019, ADR-0043 und ADR-0051
- **Kontext:** Eine neue Git-Arbeitskopie enthält nur, was in Git steht. Es fehlen installierte Pakete
  und `.env`, und zwei Agenten starten dieselbe Web-App auf demselben Port. Der Mensch musste das je
  Agent von Hand richten. Zugleich ist ein Einrichtungsbefehl Code aus dem Projekt, und eine
  mitgenommene `.env` darf nie in einem Commit landen.
- **Entscheidung (`devwerft_core::copies`):**
  - **Einmal je Projekt einstellen:** Einrichtungsbefehl, mitzunehmende Dateien und Ort. DEVwerft
    schlägt beides aus Sperrdateien und vorhandenen `.env`-Dateien vor, übernimmt es aber erst auf
    Klick. Die Einstellungen liegen in `arbeitskopien.json` im Konfigordner der App, nicht im Projekt:
    Ein Pull oder ein Agent kann den Befehl so nicht ändern.
  - **Befehle ohne Shell:** Ein Befehl je Zeile, in Programm und Argumente zerlegt. Verkettungen und
    Umleitungen lehnt DEVwerft ab und verweist auf ein Skript.
  - **Vertrauensprüfung und Abschottung:** Vor der Einrichtung gilt `trust::check` wie vor einem
    Agenten. Skripte aus dem Projekt, die der Befehl nennt, gehören in Arbeitskopien mit zu dem, was
    freigegeben wird. Die Befehle laufen über `sandbox::command` und `sandbox::finish`, also mit
    Schutz, Zeitlimit und Anhalten.
  - **Zehn Ports je Kopie:** ab 23100, unterhalb der Bereiche, aus denen Betriebssysteme von selbst
    Ports vergeben. Belegte Blöcke werden übersprungen. Der erste Port steht in `PORT`, für die
    Einrichtung und für den Agenten. Der Auftrag nennt ihn zusätzlich, weil manche Werkzeuge `PORT`
    nicht beachten. Verlauf und Anzeige behalten den Auftrag, wie er geschrieben wurde.
  - **Geheimdateien doppelt gesichert:** Mitgenommenes steht in `info/exclude`. Weil `git add -f` das
    umgeht, lässt DEVwerft es bei eigenen Commits aus und sieht vor dem Übernehmen in allen Commits
    der Kopie nach, auch in älteren und unter anderem Namen (gleicher Inhalt). Findet es etwas, wird
    nichts übernommen. Auf Klick fasst es die Commits ohne diese Dateien neu zusammen.
  - **Basis-Branch wählbar**, auch einer, den nur der Server kennt. Übernommen wird nur, wenn das
    Projekt gerade auf diesem Branch steht. Sonst landete die Arbeit still woanders.
  - **Platz anzeigen und freigeben:** Gelöscht werden nur bekannte, von Git ignorierte Ordner mit
    Paketen und Bauergebnissen. Danach gilt die Kopie als nicht eingerichtet.
- **Verworfen:**
  - *Einstellungen als Datei im Projekt:* für Teams bequem, aber jeder Pull könnte dann einen Befehl
    unterschieben. Der Vorschlag aus den Sperrdateien deckt den üblichen Fall.
  - *`node_modules` verlinken oder kopieren:* Agenten ändern Pakete, und zwei Kopien würden sich dann
    gegenseitig stören. Die Paketmanager haben eigene Zwischenspeicher.
  - *Netzwerk je Agent abtrennen (eigener Netzraum):* geht nur unter Linux, und der Mensch könnte die
    Seite nicht im Browser öffnen.
  - *`.env` umschreiben, um den Port einzutragen:* verändert Dateien, deren Aufbau wir nicht kennen.
- **Grenzen:**
  - `npm ci` und Verwandte führen Skripte aus `package.json` und aus Paketen aus. Die Freigabe zeigt sie
    nicht, gehalten werden sie von der Abschottung. Wo es keine gibt (Windows), schützt nur, dass
    Zugangsdaten nicht in der Umgebung stehen.
  - Erkannt werden Geheimdateien an Pfad und Inhalt. Schreibt ein Agent einen einzelnen Schlüssel in
    eine andere Datei, fällt das hier nicht auf.
  - `info/exclude` gilt für das ganze Repository, also auch für den Projektordner.
  - Neu zusammengefasste Commits bleiben bis zum Aufräumen von Git im lokalen Reflog. Sie werden nicht
    übertragen.
  - Ein fest im Code eingetragener Port hört nicht auf `PORT`. Dann muss der Agent ihn beim Start ändern.
  - Agenten im Modus „Vorsichtig“ können keine Server starten.
- **Folgen:** `parallel.rs` ruft nur noch `copies::Copies` auf. Neuer Code, der in Arbeitskopien
  committet oder daraus übernimmt, geht über `git::Withheld`.
