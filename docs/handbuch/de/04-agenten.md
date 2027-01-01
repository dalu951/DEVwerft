# Mit Agenten arbeiten

Im Bereich **Sitzungen** gibst du Agenten direkt Aufträge. Es gibt drei Arbeitsweisen.

## Feature bauen

Der geführte Weg für alles, was bleiben soll. Beschreibe, was entstehen soll, und DEVwerft geht jedes Mal dieselben Schritte:

1. **Vorbereiten:** Ein eigener Branch, damit dein Hauptstand sauber bleibt.
2. **Planen:** Der Agent liest den Code und plant, ohne etwas zu ändern.
3. **Tests zuerst:** Er schreibt Tests, die noch scheitern.
4. **Umsetzen:** Er baut, bis alle Prüfungen grün sind.
5. **Review:** Er liest seine Änderungen kritisch durch und behebt Fehler.
6. **Abschluss-Prüfung:** DEVwerft prüft selbst noch einmal, auch auf Passwörter im Code.
7. **Übergeben:** Commit und auf Wunsch Push und Pull Request.

Die Aufgabe kann auch aus der Roadmap oder aus einem offenen Issue kommen. Bei größeren Vorhaben schaltest du die Forschung ein: Dann klärt DEVwerft erst, was nötig ist, und plant Großes in die Roadmap ein.

Löscht oder überspringt der Agent unterwegs Tests, fragt DEVwerft ihn einmal danach. Bleibt es dabei, siehst du den Hinweis im Ablauf und im Pull Request. Mit „Am Ende mit eingebauten Fehlern prüfen, ob die Tests etwas taugen“ kommen in der Abschluss-Prüfung kleine Fehler in eine Kopie. Bemerkt sie kein Test, bessert der Agent die Tests einmal nach. Das dauert bis zu 10 Minuten länger.

### Anhalten und Zeitlimit

„Anhalten“ beendet den Agenten und alles, was er gestartet hat, auch laufende Tests. Das dauert höchstens ein paar Sekunden. Was schon geändert wurde, bleibt auf dem Branch liegen.

Wird ein Testlauf oder Build nicht fertig, beendet DEVwerft ihn nach 30 Minuten, zeigt „nicht fertig geworden“ und lässt den Agenten nachbessern. Brauchen deine Prüfungen immer länger, erhöhe unter **Einrichtung** das „Zeitlimit für Prüfungen“.

### Der Rechner bleibt wach

Solange Agenten arbeiten oder in „Mein Produkt“ ein Bau vorgemerkt ist, schläft dein Rechner nicht von selbst ein. Der Bildschirm geht trotzdem aus. Sind alle fertig oder warten sie auf dich, gilt wieder deine übliche Einstellung.

- **Auf Akku** darf der Rechner einschlafen, damit der Akku nicht leer wird. Schließ für lange Arbeit das Netzteil an.
- **Klappst du den Deckel zu** oder legst den Rechner selbst schlafen, schläft er meist trotzdem ein. Die Arbeit ruht dann, bis er wieder wach ist. Bricht der Agent dabei ab, machst du mit „Fortsetzen“ weiter.
- **In der Pause an einer Nutzungsgrenze** darf er auch einschlafen. Weiter geht es, sobald er wieder wach ist.
- **Startest du einen Agenten selbst im Terminal,** bleibt der Rechner dafür nicht wach.

Ausschalten kannst du das unter **Einrichtung** mit „Rechner beim Arbeiten wach halten“. Dort steht auch, ob es gerade gilt.

### Wenn etwas im Issue versteckt ist

Issues können Text enthalten, den der Git-Dienst nicht anzeigt. So versuchen Fremde, Agenten heimlich Anweisungen zu geben. DEVwerft entfernt solche Stellen, bevor der Agent das Issue bekommt. „1 versteckte Stelle entfernt“ zeigt dir, was dort stand. Oft ist es harmlos, etwa ein Hinweis aus einer Vorlage. Sichtbaren Text prüft DEVwerft nicht: Lies ein fremdes Issue, bevor du es bauen lässt.

## Freie Sitzung

Für Fragen, Experimente und kleine Änderungen. Du schreibst, der Agent antwortet und arbeitet. Nachfragen gehen in derselben Sitzung.

Bei „Freiheit“ legst du fest, was er darf:

- **Nur lesen:** Er schaut sich um und ändert nichts.
- **Vorsichtig:** Er bearbeitet Dateien, führt aber keine Befehle aus.
- **Selbstständig:** Er führt auch Befehle aus. Codex tut das schon bei „Vorsichtig“, aber nur im Projekt. Mit „Rückfragen an mich“ fragt er dort vorher.

Claude Code lässt in „Selbstständig“ jeden Befehl bei Anthropic prüfen. Mit einem eigenen Modell geht das nicht, dort fängt der Schutz von DEVwerft die Befehle auf. Nötig ist dafür eine besondere Form des Schutzes, die es bisher nur unter Linux gibt, und auch dort nicht auf jedem System: Ubuntu 24.04 etwa sperrt ihn ab Werk. Fehlt er oder ist er ausgeschaltet, steht vor dem Start unter „Freiheit“ ein Hinweis. Claude Code bearbeitet dann nur Dateien oder fragt dich vor jedem Befehl.

Gemini CLI fragt vor jeder Änderung an Baudateien wie `package.json`. Ohne „Rückfragen an mich“ erlaubt DEVwerft das für Dateien in deinem Projekt, sonst entscheidest du.

OpenCode ändert in „Nur lesen“ und „Vorsichtig“ nichts außerhalb deines Projekts, egal ob Version 1 oder 2. In „Vorsichtig“ lässt es außerdem seine eigenen Einstellungen im Projekt in Ruhe. Plugins und MCP-Server sind davon ausgenommen: Sie halten sich nicht an die Freiheit.

Mit „Rückfragen an mich“ fragen alle Agenten nach, statt still abzulehnen, wenn etwas über die Freiheit hinausgeht. Du antwortest in der Sitzung oder auf dem [Handy](09-handy.md). Gemini CLI und OpenCode 1 bitten nur um Freigaben und stellen keine eigenen Fragen. Bei OpenCode brauchst du dafür Version 2. OpenCode 1 arbeitet mit Rückfragen auch ohne Helfer-Agenten.

Sagt dir eine Frage nichts, klicke auf das ? im Kreis neben der Frage. Dein Agent erklärt dir dann ohne Fachwörter, worum es geht, was jede Möglichkeit bedeutet und was für dich passen könnte. Das ist ein eigener kurzer Auftrag und zählt zum Verbrauch. Ausgewählt wird dabei nichts, und nachlesen kannst du die Erklärung, bis du DEVwerft beendest. Am Handy geht das auch, wenn du die Fernsteuerung erlaubt hast. Bei Freigaben gibt es das ? nicht.

Klappt das Nachfragen bei einem Agenten einmal nicht, arbeitet er ohne Rückfragen weiter und lässt aus, was er nicht darf. In der Sitzung steht dann ein Hinweis.

Codex sagt mit „Rückfragen an mich“ auch, wie viel von deinem Kontingent noch übrig ist. Nach dem ersten Auftrag steht unter der Agentenauswahl der Rest in Prozent und die Uhrzeit, ab der der Anbieter neu zählt. Mit einem eigenen Modell fehlt die Angabe.

Kimi Code braucht für „Nur lesen“ mindestens Version 2.11. Damit steht es auch bei „Feature bauen“ und „Mein Produkt“ zur Wahl. Erlaubst du ihm mitten im Gespräch mehr, beginnt es eine neue Unterhaltung und bekommt das Gesagte mit. Dateien liest es dann noch einmal.

### Gemini CLI mit privatem Google-Konto

Seit dem 18. Juni 2026 lässt Google Gemini CLI mit privaten Konten nicht mehr arbeiten, auch nicht mit Google AI Pro oder Ultra. Firmenkonten mit Gemini Code Assist Standard oder Enterprise sind nicht betroffen. Du hast zwei Wege, beide stehen auch unter **Einrichtung** bei Gemini CLI:

- **Antigravity CLI** ist der Nachfolger von Google und nimmt dein Google-Konto. [Installiere es](https://antigravity.google/docs/install/?tab=cli) und melde dich im Terminal einmal mit `agy login` an, unter Linux mit `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy login` und unter Windows in PowerShell mit `$env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE='true'; agy login`. Sonst liegt die Anmeldung dort im Schlüsselbund, und an den kommt ein geschützter Agent nicht heran. `agy plugin import gemini` nimmt Einstellungen von Gemini CLI mit.
- **API-Schlüssel:** Starte `gemini` im Terminal, gib `/auth` ein und wähle „Use Gemini API Key“. Google rechnet dann nach Verbrauch ab.

Google erlaubt ausdrücklich, Antigravity CLI aus Programmen wie DEVwerft zu starten, auch ohne Aufsicht. In Googles Forum berichtet trotzdem jemand von einer Sperre nach solchen Läufen, die Ursache ist offen. Laut Google trifft eine Sperre nur Antigravity, nicht dein übriges Google-Konto. Wer sichergehen will, nimmt einen API-Schlüssel.

Hast du in Antigravity CLI eingestellt, dass Befehle ohne Rückfrage laufen, kann DEVwerft das für „Rückfragen an mich“ nicht umstellen. Der Agent arbeitet dann ohne Rückfragen und lässt aus, was er nicht darf.

### Nachsteuern, während der Agent arbeitet

Dir fällt etwas ein, während der Agent noch beschäftigt ist? Schreib einfach weiter, du musst ihn nicht anhalten.

- **Einreihen:** Die Nachricht wartet unter „Danach dran“ und geht los, sobald der Agent mit dem laufenden Auftrag fertig ist. Bis zu 20 Nachrichten können warten, auch mit Bildern und Dateien. Mit den Pfeilen änderst du die Reihenfolge, „Ändern“ holt eine Nachricht zurück ins Textfeld, ✕ entfernt sie.
- **Sofort sagen:** Der Agent liest es nach seinem nächsten Arbeitsschritt und berücksichtigt es gleich. So lenkst du um, wenn er in die falsche Richtung läuft. Das kann bisher nur Claude Code, und nur ohne Anhang.

Schlägt ein Auftrag fehl oder hältst du ihn an, geht nichts von selbst weiter. Die Nachrichten stehen dann unter „Wartet noch“, auch nach einem Neustart von DEVwerft. „Jetzt senden“ macht mit der ersten weiter.

Jede eingereihte Nachricht zählt als eigener Auftrag. Ist dein Budget aufgebraucht, wartet sie, bis du „Jetzt senden“ wählst und zustimmst.

### Zurückgehen und neu abzweigen

Ist ein Auftrag schiefgegangen, gehst du einfach zurück. Vor jedem Auftrag hält DEVwerft alle Dateien deines Projekts fest, auch neue und solche, die du noch nicht gesichert hast. Unter dem Auftrag steht dann „Hierher zurück“. Du siehst zuerst, welche Dateien sich ändern, und hast zwei Möglichkeiten:

- **Dateien zurücksetzen:** Die Dateien stehen wieder genau so da wie vor diesem Auftrag. Die Sitzung geht weiter, und der Agent erfährt mit deiner nächsten Nachricht davon.
- **Neue Sitzung ab hier:** Der Agent kennt nur, was vor diesem Auftrag war. Im Textfeld steht eine Kurzfassung und am Ende dein Auftrag von damals. Ändere ihn und starte. Mit „Auch die Dateien zurücksetzen“ probierst du es vom selben Ausgangspunkt noch einmal anders.

Auch was du seit dem Auftrag selbst geändert hast, geht dabei zurück. Verloren ist es nicht: DEVwerft hält vorher den jetzigen Stand fest, und „Rückgängig“ im Verlauf der Sitzung holt ihn wieder.

Das bleibt, wie es ist:

- **Commits und Branch.** Hat der Agent schon committet, erscheint das Zurückgenommene unter **Code → Git** als Änderung.
- **Dateien, die Git ignoriert,** etwa `.env` oder installierte Pakete, dazu Submodule und einzelne Dateien über 100 MB.
- **Daten deines Produkts.** Hat es eine eigene Datenbank, gehst du besser in [Mein Produkt](02-mein-produkt.md) zurück, dort passen Code, Daten und Plan zusammen.

Solange im Projekt ein Agent arbeitet, geht es nicht zurück. Löschst du eine Sitzung im Papierkorb endgültig, verschwinden auch ihre Stände. In „Feature bauen“, „Parallel“ und bei Aufträgen vom Handy gibt es sie nicht. Bilder und Dateien von damals hängst du in der neuen Sitzung neu an.

## Bilder und Dateien anhängen

Oft zeigt ein Bild schneller, was du meinst: ein Bildschirmfoto vom Fehler, eine Skizze oder eine Liste als Datei. Bei „Feature bauen“, in der freien Sitzung und in [Mein Produkt](02-mein-produkt.md) hängst du sie so an:

- **Einfügen:** Bildschirmfoto oder Datei kopieren und im Textfeld mit Strg+V einfügen, am Mac mit Cmd+V.
- **Ziehen:** Dateien aus dem Dateimanager auf das Textfeld ziehen.
- **Auswählen:** Klicke auf „Datei anhängen“.

Es gehen bis zu 10 Dateien mit je 25 MB. Text, PDF und Bilder verstehen Agenten am besten. Eine Word- oder Excel-Datei speicherst du besser vorher als PDF.

**Nicht jedes Modell kann Bilder sehen.** Dann sagt DEVwerft das vor dem Start. Du kannst trotzdem loslegen, der Agent bekommt aber nur den Dateinamen. Beschreibe in dem Fall, was zu sehen ist. Bei einem eigenen Modell prüft DEVwerft das mit einem Beispielbild.

Anhänge liegen als Kopie im App-Ordner und kommen nicht von selbst in dein Projekt. Soll ein Bild Teil des Projekts werden, schreibe das in den Auftrag. Entfernst du den Eintrag, bleiben sie bei ihm im Papierkorb. Erst wenn du ihn dort endgültig löschst, sind auch seine Anhänge weg.

## Aufträge diktieren

Unter den Feldern für Aufträge, Wünsche und Anmerkungen steht der Knopf „Diktieren“. Beim ersten Mal lädst du dafür ein Sprachmodell:

- **Schnell** (264 MB) reicht für die meisten Aufträge und läuft auf jedem neueren Rechner flott.
- **Genau** (574 MB) macht weniger Fehler, braucht zum Umwandeln aber etwa fünfmal so lange.

Danach geht es ohne Internet:

1. Klicke auf „Diktieren“ und sprich. Beim ersten Mal fragt dein System vielleicht, ob DEVwerft das Mikrofon benutzen darf.
2. Klicke auf „Fertig gesprochen“. Kurz darauf steht der Text dort, wo die Schreibmarke war.
3. Lies ihn durch, verbessere ihn und schick ihn selbst ab. Von selbst startet nichts.

DEVwerft versteht Deutsch und Englisch, die Sprache wählst du neben der Aufnahme. Eine Aufnahme dauert höchstens fünf Minuten. Sie bleibt im Arbeitsspeicher und ist nach dem Umwandeln weg. Unter **Agenten → Modelle** wechselst oder löschst du das Sprachmodell. Am Handy diktierst du mit der Tastatur deines Geräts.

## Wenn DEVwerft nach deinem Vertrauen fragt

Manche Projekte bringen Dateien mit, die Agenten von selbst laden oder ausführen: Einstellungen mit automatischen Befehlen, MCP-Server, Plugins und Skills. In einem fremden Projekt kann darin Schädliches stecken. Deshalb startet kein Agent, bevor du sie gesehen hast.

- DEVwerft zeigt dir jede Datei und was sie startet. „Inhalt ansehen“ öffnet den Text. Kennst du die Herkunft des Projekts, wähle „Freigeben“, sonst „Nicht freigeben“.
- Ändert sich später etwas daran, etwa durch einen Pull oder Merge, fragt DEVwerft erneut. „Änderung ansehen“ zeigt dir, was anders ist.
- Auch Arbeit im Hintergrund wartet so lange. In der Übersicht des Projekts steht dann ein Hinweis mit „Ansehen“.
- Was du selbst in DEVwerft einrichtest, etwa einen MCP-Server, musst du nicht noch einmal freigeben.

Die Freigabe ersetzt kein Lesen: DEVwerft sagt dir, dass etwas neu ist, nicht, ob es harmlos ist. Anleitungen wie `AGENTS.md` fragt es nicht ab.

## Parallel

Mehrere Agenten arbeiten gleichzeitig an verschiedenen Aufgaben. Jeder bekommt seine eigene Kopie des Projekts, dein Ordner bleibt unberührt. Fertiges übernimmst du mit einem Klick. Haben zwei dieselbe Stelle geändert, wählst du mit „Lösung wählen“ selbst aus oder lässt mit „Agent löst den Konflikt“ einen Agenten ran. Dein Projekt bleibt unverändert, bis du die Arbeit danach übernimmst.

Manchmal hält ein Agent einen Konflikt für gelöst, obwohl noch Konfliktzeichen wie `<<<<<<<` in einer Datei stehen. DEVwerft übernimmt dann nichts und zeigt dir die Stellen. Mit „Agent räumt auf“ bessert der Agent nach. Gehören die Zeichen dorthin, etwa in ein Beispiel, wähle „Ist Absicht, weiter“.

Liegt in deinem Projektordner noch Ungesichertes, zum Beispiel weil du in einer Sitzung zurückgegangen bist, fragt DEVwerft vor dem Übernehmen nach. „Sichern und übernehmen“ macht daraus einen eigenen Commit und holt dann die Arbeit des Agenten.

Im Projektordner selbst braucht „Feature bauen“ den Platz für sich, ebenso „Mein Produkt“. Arbeitet dort schon ein Agent, sagt DEVwerft, welcher. Soll mehr zugleich geschehen, nimm „Parallel“.

### Damit jeder gleich loslegen kann

Eine neue Kopie enthält nur, was in Git steht. Pakete und Dateien wie `.env` fehlen. Unter „Neue Arbeitskopien vorbereiten“ stellst du das einmal je Projekt ein. Mit „Vorschlag übernehmen“ nimmst du, was DEVwerft im Projekt erkannt hat, mit „Anpassen“ legst du selbst fest:

- **Einrichtungsbefehl:** läuft einmal in jeder neuen Kopie, bevor der Agent beginnt, zum Beispiel `npm ci`. Er läuft mit demselben Schutz wie deine Agenten.
- **Dateien mitnehmen:** zum Beispiel `.env`. Der Agent kann sie lesen, in Commits kommen sie nicht. Hat ein Agent sie trotzdem gesichert, übernimmt DEVwerft nichts und bietet „Herausnehmen und übernehmen“ an.
- **Ort:** wo die Kopien liegen.

Jede Kopie bekommt ihren eigenen Port. Zwei Agenten können also dieselbe Web-App gleichzeitig starten. Ist der Port fest im Code eingetragen, muss der Agent ihn beim Start ändern.

Unter „Ausgehend von“ wählst du den Branch, auf dem ein Agent aufbaut. Übernehmen kannst du die Arbeit, wenn dein Projekt gerade auf diesem Branch steht.

### Speicherplatz

Installierte Pakete brauchen viel Platz. DEVwerft zeigt, wie viel die Kopien belegen, und löscht auf Klick Pakete und Bauergebnisse. Die Arbeit bleibt, und vor dem nächsten Auftrag läuft die Einrichtung noch einmal.

## Projektleitung

Unter **Projektleitung** schreibst du in eigenen Worten, was entstehen oder sich ändern soll. Die Leitung sieht sich dein Projekt an, antwortet dir und verteilt die Arbeit an Pins. Ein Pin ist ein eigener Agent mit einem klaren Auftrag. Du kannst jederzeit weiterschreiben, auch während gearbeitet wird.

Jeder Pin arbeitet in seiner eigenen Kopie des Projekts. DEVwerft prüft das Ergebnis, lässt bei Fehlern nachbessern und übernimmt es dann in dein Projekt. Sind alle fertig, liest die Leitung die Berichte und sagt dir, was geschafft ist. Fehlt noch etwas, startet sie bis zu dreimal selbst weitere Pins.

### Keine Datei doppelt

Bis zu zehn Pins arbeiten zugleich. Jeder besitzt bestimmte Dateien und Ordner. DEVwerft startet einen Pin erst, wenn niemand anderes daran arbeitet. Braucht er etwas davon, wartet er, und du siehst, auf wen. Ändert ein Pin trotzdem eine fremde Datei, legt DEVwerft sie zurück. Ist der andere Pin schon fertig, bekommt der Pin dabei gleich dessen Stand und kann darauf aufbauen. Arbeitest du selbst nebenher an denselben Dateien, kann es wie sonst auch zu einem Konflikt kommen. Den löst dann der Pin.

### Was Pins dürfen

Unter „Agent und Berechtigungen“ wählst du den Agenten und legst fest:

- **Was Pins dürfen:** nur Dateien bearbeiten oder auch Befehle ausführen.
- **Geprüfte Arbeit ohne Rückfrage übernehmen:** Ist das aus, wartet fertige Arbeit auf „Übernehmen“.
- **Danach zum Git-Dienst übertragen:** Der Branch landet nach jedem Übernehmen bei deinem Git-Dienst.
- **Nach einer Nutzungsgrenze von selbst weitermachen:** Das ist anfangs an.

„Alles erlauben“ schaltet Befehle, Übernehmen und Übertragen auf einmal ein. Dein Budget, die Abschottung und die Prüfungen gelten weiter.

### Wenn ein Pin nicht weiterkommt

Die Karte sagt, warum. Mit einer Nachricht an den Pin gibst du ihm einen Hinweis, dann versucht er es noch einmal. „Noch einmal versuchen“ geht auch ohne. „Verwerfen“ löscht seine Arbeit. Liegen in deinem Projektordner ungesicherte Änderungen, hilft „Änderungen sichern und übernehmen“.

Erreicht dein Agent seine Nutzungsgrenze, machen die Pins Pause. An jedem steht, wann er von selbst weitermacht. Nennt der Agent keine Zeit, geht es in einer Stunde weiter. Das geschieht je Pin einmal und nur, solange dein Budget reicht. DEVwerft muss dann laufen, ein Neustart dazwischen stört nicht. „Doch nicht“ nimmt es für einen Pin zurück, „Alles anhalten“ für alle. „Fortsetzen“ macht sofort weiter. Manche Abos erlauben nur Arbeit, bei der du dabei bist. Dann warten die Pins auf dich.

Beendest du DEVwerft, während Pins arbeiten, ruhen sie danach. Ihre Arbeit bleibt erhalten, „Alle fortsetzen“ macht dort weiter. Das Gespräch und die Pins gehören nicht zur Sicherung.

## Wenn die Arbeit unterbrochen wird

Unter der Arbeit steht dann, warum sie steht und wie es weitergeht. Das gilt für „Feature bauen“, freie Sitzungen und parallele Agenten.

### Nutzungsgrenze erreicht

Abos erlauben nur eine bestimmte Menge Arbeit in ein paar Stunden. Ist sie aufgebraucht, zeigt DEVwerft, ab wann dein Agent wieder Aufträge annimmt, sofern er es verrät. Du hast die Wahl:

- **Von selbst fortsetzen:** DEVwerft macht zur genannten Zeit weiter, oder in einer Stunde, wenn der Agent keine nennt. Das geschieht einmal und nur, solange dein Budget reicht. DEVwerft muss dann laufen. Arbeitet im Projekt gerade ein anderer Agent, geht es direkt danach weiter. Klappt es nicht, steht der Grund unter **Wartet auf dich**. „Doch nicht“ nimmt es zurück.
- **Jetzt fortsetzen:** zum Beispiel, wenn du dein Kontingent erweitert hast.

Manche Abos erlauben nur Arbeit, bei der du dabei bist, zum Beispiel das von Kimi. Dann fehlt das Fortsetzen von selbst, und DEVwerft nennt den Grund. Mehr dazu unter [Konten](08-anpassen.md).

### DEVwerft wurde beendet

Beim nächsten Start steht unter **Wartet auf dich**, was unterbrochen wurde, auch wenn der Agent gerade auf deine Antwort wartete. Mit „Öffnen“ kommst du hin, dann wähle „Jetzt fortsetzen“. Die alte Freigabe gilt nicht mehr, der Agent fragt bei Bedarf neu. „Mein Produkt“ geht von selbst weiter. Einen Ablauf findest du unter „Letzte Abläufe“. Fertige Schritte bleiben fertig, nur der angefangene beginnt neu. Hast du inzwischen Dateien geändert, prüft DEVwerft sie vorher noch einmal. Die Forschung vor einem Ablauf beginnt von vorn.

## Alles, was auf dich wartet

Ganz oben in der Seitenleiste steht **Wartet auf dich**, mit einer Zahl, sobald es etwas gibt. Dort findest du aus allen Projekten:

- **Fragen und Freigaben:** Hier steht Arbeit still, bis du etwas tust. Fragen aus einer Sitzung beantwortest du mit „Hier antworten“, zu allem anderen bringt dich „Öffnen“.
- **Rote CI und geprüfte Pull Requests**, deren Ergebnis du noch nicht gesendet hast.
- **Unterbrochenes**, zum Beispiel, weil DEVwerft beendet wurde oder eine Nutzungsgrenze erreicht ist.
- **Fertiges**, auch ein lokales Modell, das geladen und geprüft ist. Es verschwindet, sobald du es geöffnet hast, oder mit „Erledigt“.
- **Vorschläge** für Automationen, wenn du etwas immer wieder aufträgst. Sie melden sich nicht von selbst. Mehr dazu unter [Eigene Automationen](07-pflege.md).

Passt es gerade nicht, wähle „In einer Stunde“ oder „Morgen früh“. Was du verschoben hast, steht unten in der Liste.

### Deine letzte Woche

Ab Montag steht hier oben ein Überblick über die Woche davor, aus allen Projekten: was fertig wurde, welche Sitzungen, Automationen und Pflegeprüfungen liefen, was scheiterte und was es gekostet hat. Klickst du auf eine Zahl, kommst du dorthin, wo sie herkommt. Nicht jeder Agent meldet Kosten, dann steht dabei, für wie viele Läufe sie gelten.

Der Überblick bleibt die Woche über gleich, bis du „Gelesen“ wählst. In einer ruhigen Woche ist es nur ein Satz. Er entsteht ohne Agent, kostet also nichts, und meldet sich nicht von selbst. Unter „Mitteilungen“ schaltest du ihn mit „Wochenüberblick zeigen“ ab.

### Mitteilungen

Ist DEVwerft nicht im Vordergrund, meldet es sich auf deinem Rechner. Unter „Mitteilungen“ schaltest du das ab oder schickst zusätzlich einen Hinweis [aufs Handy](09-handy.md).

## Frühere Arbeit wiederfinden

Unter **Sitzungen → Verlauf** stehen alle Sitzungen und Abläufe. Gib ein Wort oder einen Satz ein, an den du dich erinnerst, und wähle „Dieses Projekt“ oder „Alle Projekte“. DEVwerft durchsucht deine Aufträge, die Antworten und die bearbeiteten Dateien. Es zeigt Einträge, in denen alle Wörter vorkommen. Text in Anführungszeichen muss genau so dastehen.

Ein Klick öffnet den Eintrag an der Fundstelle. Mit „Fortsetzen“ arbeitest du in derselben Sitzung weiter.

### Aus dem Terminal übernehmen

Hast du mit einem Agenten direkt im Terminal gearbeitet, findest du die Unterhaltungen zu diesem Projekt unter „Aus dem Terminal“. „Übernehmen“ legt eine Kopie in den Verlauf. Das Original bleibt, wie es ist. Arbeitest du danach im Terminal weiter, erscheint das Neue nicht in DEVwerft.

### An einen anderen Agenten übergeben

Kommt ein Agent nicht weiter oder ist sein Kontingent aufgebraucht, wähle „An anderen Agenten übergeben“. DEVwerft schreibt eine Kurzfassung: deine Aufträge, die letzte Antwort und den Stand laut Git. Lies sie durch und ergänze, was fehlt, etwa eine Entscheidung aus der Mitte des Gesprächs. Der neue Agent beginnt erst, wenn du startest.

### Aufräumen

- „Entfernen“ legt einen Eintrag in den Papierkorb. Dort holst du ihn mit „Zurückholen“ wieder.
- Unter „Aufräumen“ legst du fest, ob alte Einträge nach 30, 90, 180 oder 365 Tagen von selbst in den Papierkorb kommen. Ohne deine Wahl geschieht das nicht. Vorher siehst du, wie viele es sind.
- Endgültig gelöscht wird nur, was du im Papierkorb selbst löschst. Die Zahlen zu Kosten und Verbrauch bleiben erhalten.

## Verlauf, Verbrauch und Budget

- Sitzungen und Abläufe laufen weiter, wenn du den Bereich wechselst. Die neuesten stehen unter „Letzte Sitzungen“ und „Letzte Abläufe“, alle im Bereich **Sitzungen → Verlauf**.
- Unter **Agenten → Modelle**, Abschnitt „Verbrauch“, siehst du Kosten und Tokens nach Modell, Projekt und Tag. Kosten melden nur manche Agenten. Es sind Schätzungen des Agenten, keine Rechnung. Mit einem Abo zeigen sie nur, wie stark du dein Kontingent nutzt. Bei eigenen Modellen erscheinen nur Tokens.
- Mit „Budget ändern“ legst du dort ein Monatsbudget fest, für alle Projekte und für das geöffnete, in Dollar, in Tokens oder beidem. Mit einem Abo oder eigenen Modellen passt das Token-Limit besser.
- Ist ein Budget aufgebraucht, startet von selbst kein Agent mehr: keine CI-Reparatur, keine Prüfung von Pull Requests, keine Ideensuche und kein weiterer Schritt in „Mein Produkt“. Läuft gerade ein Ablauf, hält er vor seinem nächsten Schritt an. Seine bisherigen Änderungen bleiben auf seinem Branch.
- Startest du selbst einen Agenten, fragt DEVwerft nach. „Trotzdem starten“ gilt nur für diesen einen Auftrag. Vom Handy aus geht das nicht.
- Ein Schritt, der schon läuft, wird nicht abgebrochen. Das Budget kann deshalb etwas überschritten werden. Codex, Gemini CLI und Antigravity CLI melden nur Tokens, für sie wirkt nur das Token-Limit. Kimi Code meldet weder Kosten noch Tokens, dort kann das Budget nicht mitzählen.
