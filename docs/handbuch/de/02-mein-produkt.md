# Mein Produkt: von der Idee zur fertigen Software

Dieser Bereich ist für alle, die etwas haben möchten und nicht programmieren wollen. Du beschreibst deine Idee, den Rest erledigt DEVwerft.

![Das Eingabefeld für die Idee in „Mein Produkt“](../bilder/de-idee.png)

## So geht's

1. Öffne **Mein Produkt** und beschreibe deine Idee, so wie du sie einem Freund erzählen würdest. Fällt dir nichts ein, fang mit einer der zwölf Beispielideen unter dem Feld an und ändere den Text, wie du willst.
2. Wähle, wie es aussehen soll. Das ist nur ein Startpunkt, du kannst es später ändern.
3. Klicke auf „Los geht's“.
4. DEVwerft fasst zusammen, was es verstanden hat. Lass weg, was du nicht brauchst, und klicke auf „Genau so bauen“. Ist noch etwas unklar, stehen dort bis zu fünf kurze Fragen, jede mit einer Empfehlung. Mit „Fragen überspringen“ gilt überall die Empfehlung. Verstehst du eine Frage nicht, klicke auf das ? im Kreis daneben.
5. Jetzt wird geplant, gebaut und geprüft. Du kannst das Fenster schließen oder etwas anderes tun.
6. Wenn alles fertig ist, öffnest du dein Produkt mit „Ansehen“.

### Eine gute Beschreibung

- **Wer** benutzt es? Zum Beispiel: nur ich, meine Familie, meine Kunden.
- **Was** soll man damit tun können? Zwei oder drei Dinge reichen für den Anfang.
- **Was** ist dir besonders wichtig? Zum Beispiel: muss auf dem Handy gut aussehen.

Eine Skizze oder ein Bildschirmfoto hilft auch: einfach einfügen, hineinziehen oder auf „Datei anhängen“ klicken. Mehr dazu unter [Mit Agenten arbeiten](04-agenten.md).

### Deine Vorlieben

Manches soll bei dir immer so sein, zum Beispiel große Schrift oder keine Anmeldung. Das musst du nicht jedes Mal sagen.

- **DEVwerft fragt dich:** Hast du dir dasselbe in zwei Produkten gewünscht, fragt es „Soll ich mir das merken?“. Ohne dein Ja merkt es sich nichts. Nach einem Nein fragt es dazu nicht wieder.
- **Gilt für jedes neue Produkt:** Unter der Idee steht, welche Vorlieben gelten. Nimm das Häkchen weg, wo es diesmal nicht passt. Auch über „Genau so bauen“ schaltest du sie mit ✕ noch ab, dann entsteht das Bild neu. Schreibst du in deiner Idee etwas anderes, geht das vor.
- **Ändern:** Mit „Vorlieben ändern“ trägst du eigene ein, änderst oder löschst sie. Das geht auch unter **Design**. Fertige Produkte und Angefangenes, das du mitbringst, bleiben, wie sie sind.
- **Vom Handy begonnene Produkte:** Dort gelten alle Vorlieben. Abschalten kannst du sie am Rechner, bevor gebaut wird.
- **Was DEVwerft erkennt:** Schriftgröße, helles oder dunkles Aussehen, Kontraste, schlichtes Aussehen, Animationen, Emojis, Anmeldung, Werbung und Cookies, Nutzung ohne Internet und am Handy, Sprache und Anrede. Namen, Adressen und Schlüssel schlägt es nie vor.

Die Liste liegt nur auf deinem Rechner. Dein Agent liest, was für ein Produkt gilt. Schreib deshalb keine Passwörter hinein.

### Etwas Angefangenes weiterbauen

Du hast bei Lovable, Bolt, Base44 oder Firebase Studio angefangen? Firebase Studio endet am 22. März 2027, hol dein Projekt vorher dort heraus. Mit anderen Webprojekten geht es genauso.

1. Wähle in **Mein Produkt** oben „Mit etwas Angefangenem“.
2. Sag, wo es liegt: eine ZIP-Datei, ein Ordner oder eine Git-Adresse, zum Beispiel von GitHub.
3. Klicke auf „Holen und ansehen“. DEVwerft erkennt den Baukasten und sagt dir, was beim fremden Dienst bleibt und welche Angaben noch fehlen.
4. Schreib auf, was sich als Nächstes ändern soll, oder lass das Feld leer. Klicke auf „Weiterbauen“.
5. Du siehst, was dein Projekt heute kann. Passt das, klicke auf „Stimmt, weiter“. DEVwerft prüft den mitgebrachten Stand, bringt ihn wenn nötig in Ordnung und baut erst dann deinen Wunsch.

Gut zu wissen:

- **Dein Original bleibt, wie es ist.** DEVwerft arbeitet in einer eigenen Kopie. Sie kennt die Adresse des Originals nicht und überträgt nichts dorthin zurück.
- **Umgezogen ist nur der Code.** Einträge, Anmeldung und hochgeladene Dateien liegen weiter bei Supabase, Firebase oder Base44. Solange dein Projekt sie braucht, brauchst du dort ein Konto.
- **Fehlende Angaben:** Baukästen geben manche Schlüssel nicht mit. DEVwerft nennt ihre Namen. Trag sie im Ordner deines Projekts in die Datei `.env.local` ein, je Zeile `NAME=Wert`. Ohne sie bleibt die Vorschau manchmal leer.
- **Echte Einträge:** Hängt dein Projekt an einer solchen Datenbank, sieht sich DEVwerft nur die Startseite an und klickt nichts an. In der Vorschau arbeitest du selbst mit deinen echten Einträgen.
- **Zugangsdaten** aus `.env`-Dateien bleiben auf deinem Rechner und kommen in keinen gesicherten Stand. Stehen welche mitten im Code, hält DEVwerft an und nennt die Datei.
- **Projekte mit Hooks oder eigenen Werkzeugen für Agenten** gibst du vor dem ersten Start frei, wie jedes fremde Projekt.

### Wo deine Daten liegen

Meistens speichert dein Produkt im Browser, und jedes Gerät hat seine eigenen Daten. Braucht deine Idee mehr, siehst du das vor dem Bauen unter „Wo die Daten liegen“:

- **Datenbank auf deinem Rechner:** für viele Einträge, die nur du benutzt. Das Produkt läuft nur auf diesem Rechner.
- **Mit Anmeldung:** Jeder hat ein Konto und sieht seine eigenen Einträge und was in seinen Gruppen geteilt ist, zum Beispiel in der Familie. Bevor das Produkt fertig ist, probiert DEVwerft mit Testkonten aus, ob das stimmt.

Beides braucht Node.js ab Version 22.13, aber kein Internet und kein Konto bei einem Anbieter. Deine Einträge liegen im Ordner `data` deines Produkts.

### Gemeinsam benutzen

So beginnt jedes neue Produkt mit Anmeldung. Dein Agent passt es an deine Idee an, Texte und Aussehen können also abweichen.

- **Gruppen:** Dein eigener Bereich gehört dir allein. Für alles Gemeinsame legst du eine Gruppe an, etwa „Familie“. Alle darin sehen dieselben Einträge.
- **Einladen:** Erstelle in der Gruppe einen Einladungslink und schick ihn, wem du willst. Er gilt sieben Tage und für bis zu 20 Menschen. Mit einem neuen Link gilt der alte nicht mehr. Wer beitritt, sieht die E-Mail-Adressen der anderen in der Gruppe.
- **Rechte:** Jeder in der Gruppe darf verwalten, eintragen oder nur lesen. So trägt die Trainerin ein, und die Eltern lesen mit. Du wählst das beim Einladungslink und änderst es später bei den Mitgliedern. Mindestens eine Person verwaltet die Gruppe. Geht sie oder wird ihr Konto gesperrt, übernimmt, wer am längsten dabei ist, zuerst jemand, der schon eintragen darf.
- **Neue Konten nur mit Einladung:** Das erste Konto auf deinem Rechner legst du einfach an. Alle weiteren brauchen einen Link.
- **Passwort vergessen:** Wer das erste Konto hat, erstellt unter „Konto“ einen Link für ein neues Passwort und gibt ihn weiter. Er gilt 24 Stunden und einmal.
- **Konto sperren:** Wer das erste Konto hat, sperrt unter „Konto“ andere Konten. Wer gesperrt ist, ist sofort auf allen Geräten abgemeldet und kommt nicht mehr hinein, auch E-Mails bekommt das Konto keine. Die Einträge bleiben, und du kannst das Konto jederzeit wieder freigeben. Einladungslinks der Gruppen, in denen das Konto ist, gelten danach nicht mehr.
- **Konto löschen:** Jeder löscht sein eigenes Konto unter „Konto“. Was er in Gruppen eingetragen hat, bleibt dort, außer er löscht es mit.
- **Auf deinem Rechner** erreicht das Produkt nur, wer davor sitzt. Damit andere es auf ihren Geräten nutzen, stellst du es auf einen Server. Wie das geht, steht weiter unten bei den Produkten mit Anmeldung.

Produkte, die du vorher gebaut hast, laufen unverändert weiter, auch ihre offene Anmeldung. Möchtest du dort Gruppen, Rechte oder das Sperren von Konten, schreib es als Wunsch.

### Erinnerungen und E-Mails

Neue Produkte mit Anmeldung erinnern von selbst, zum Beispiel an das Training morgen. Stell unter einem Eintrag mit *Erinnern* Tag und Uhrzeit ein. Dann bekommen alle in der Gruppe eine Nachricht im Produkt.

Läuft dein Produkt auf deinem Server, kommen Erinnerungen auf Wunsch auch per E-Mail:

1. **Postfach eintragen:** In der Datei `E-MAILS.md` im Paket steht, wie du dein Postfach auf dem Server einträgst. Nimm am besten eines nur für dein Produkt.
2. **Einschalten:** Jeder schaltet E-Mails unter *Konto* selbst ein und bestätigt seine Adresse mit einem Link.
3. **Abbestellen:** Das geht im Produkt und mit dem Link in jeder E-Mail.

- **Nie aus der Vorschau:** Auf deinem Rechner und beim Ausprobieren verschickt der Baustein keine E-Mail. Du siehst die Nachrichten nur im Produkt.
- **Dein Passwort** steht nur auf deinem Server. DEVwerft und dein Agent bekommen es nicht.
- **Nichts doppelt:** Jede Erinnerung geht höchstens einmal als E-Mail hinaus, auch nach einem Neustart. Am Tag sind es höchstens 100, das kannst du ändern.
- **Grenze:** Erinnerungen gelten einmal, nicht jede Woche neu. Postfächer bei Outlook.com und Hotmail gehen nicht. Ob eine E-Mail im Spam-Ordner landet, sieht das Produkt nicht.

### Fotos und Dateien

Ein Foto zur Pflanze, ein Beleg zur Ausgabe: In neuen Produkten mit Datenbank oder Anmeldung hängst du mit *Foto oder Datei anhängen* etwas an einen Eintrag. Am Handy nimmst du das Foto auch gleich auf.

- **Was geht:** Fotos, PDF, Texte und Dateien aus Word, Excel, PowerPoint und LibreOffice. Jede darf 10 MB groß sein, an einem Eintrag hängen höchstens 20. Lässt sich ein Foto nicht öffnen, zum Beispiel ein HEIC vom iPhone am Computer, speichere es vorher als JPEG.
- **Kein Aufnahmeort:** Fotos werden verkleinert. Ort, Uhrzeit und Kamera fallen dabei weg. In anderen Dateien, auch in Fotos in einem Word-Dokument, bleibt alles, wie es ist.
- **Wer sie sieht:** Nur wer auch den Eintrag sieht. Mit der Adresse eines Fotos allein kommt niemand heran. Fotos öffnet der Browser, alles andere speichert er. Auf Viren prüft das Produkt nichts.
- **Platz:** Alle zusammen belegen höchstens 1000 MB, ein einzelnes Konto höchstens die Hälfte. Mehr erlaubst du mit `FILES_LIMIT_MB`, wie es in der `README.md` deines Produkts steht.
- **Zurückgehen und Sichern:** Gehst du auf einen früheren Stand zurück und nimmst die Einträge von damals, kommen auch deren Fotos und Dateien wieder. In einer Sicherung mit Passwort sind sie dabei. Löschst du einen Eintrag, sind sie im Produkt weg, in früheren Kopien bleiben sie.

Produkte, die du vorher gebaut hast, bleiben, wie sie sind. Möchtest du dort Fotos, schreib es als Wunsch.

### Tabellen einlesen und speichern

Neue Produkte mit Datenbank oder Anmeldung nehmen Listen aus Excel auf, zum Beispiel die Mitglieder deines Vereins. Dein Agent passt die Spalten an deine Idee an.

1. **In Excel speichern:** Wähle *Speichern unter* und dann *CSV UTF-8*. Excel-Dateien selbst liest das Produkt nicht.
2. **Datei wählen:** Öffne in deinem Produkt *Tabelle einlesen oder speichern*. Du siehst, welche Spalte wohin kommt, was wegbleibt und wie die ersten Einträge aussehen.
3. **Übernehmen:** Stimmt eine Zeile nicht, steht da, welche und warum. Bis alles passt, ändert sich nichts. Einträge, die es genau so schon gibt, kommen nicht doppelt.

Auf einmal gehen bis zu 5000 Zeilen. Mit Anmeldung landet die Tabelle in der Gruppe, die du gerade ansiehst.

*Als Tabelle speichern* gibt dir alles aus der Liste als CSV-Datei für Excel. Beginnt ein Text mit `=`, `+`, `-` oder `@`, steht in der Datei ein `'` davor, damit Excel nichts ausführt. Beim Einlesen verschwindet es wieder.

### Dauer und Kosten

Über „Genau so bauen“ steht, wie lange der Bau etwa dauert und was er kosten kann. Lässt du etwas weg, ändert sich die Schätzung mit.

- **Immer eine Spanne:** Vier von fünf Produkten sollen darin liegen. Vor deinem ersten Produkt stützt sie sich auf echte Probeläufe und darauf, wie schnell dein Agent deine Idee verstanden hat. Das ist grob, und das steht dabei.
- **Sie lernt dazu:** Nach jedem fertigen Produkt vergleicht DEVwerft Schätzung und Ergebnis. Lag sie daneben, rückt die nächste nach. Hat sie gestimmt, wird die Spanne enger. Du siehst, wie viele deiner Schätzungen gestimmt haben. Diese Zahlen bleiben auf deinem Rechner.
- **Während des Baus:** Nach dem ersten fertigen Schritt siehst du, womit am Ende zu rechnen ist. Mit jedem Schritt wird das genauer.
- **Abo:** Statt eines Betrags siehst du die Zeit. Der Bau braucht einen Teil deines Kontingents. Meldet dein Agent, wie viel davon übrig ist, steht es während des Baus dabei.
- **Eigenes Modell:** Es kostet nichts je Auftrag, deshalb steht dort nur die Zeit.
- **Grenze:** Mit „Anhalten und mich fragen bei“ legst du fest, wie viel dieser Bau höchstens kosten oder dauern soll. Bezahlst du nach Verbrauch, ist eine Grenze schon eingetragen. Während des Baus änderst du sie mit „Grenze ändern“.
- **Am Ende** stehen Schätzung und tatsächlicher Aufwand unter „Dauer und Kosten“ nebeneinander.
- **Wofür bisher:** Dort steht, welcher Teil der Arbeit wie viel gebraucht hat und welches Modell ihn gemacht hat.

Gezählt wird die Zeit, in der gearbeitet wird, ohne Pausen. Einen laufenden Schritt bricht DEVwerft nicht ab, deshalb kann es etwas mehr werden als deine Grenze. Sie gilt nur bis zur ersten fertigen Fassung. Danach gilt dein Monatsbudget. Lassen sich die Kosten nicht schätzen, zählt die Grenze in Stunden.

### Heute Nacht bauen

Brauchst du Rechner und Kontingent gerade selbst, klicke neben „Genau so bauen“ auf „Heute Nacht bauen“. Wähle eine Uhrzeit und klicke auf „Vormerken“. Zu dieser Zeit beginnt der Bau von selbst, genau einmal.

- **Lass den Rechner an** und DEVwerft laufen, einen Laptop am Strom und aufgeklappt. Bis es losgeht, schläft der Rechner dann nicht von selbst ein.
- **Doch verschlafen?** War der Rechner zur gewählten Zeit aus oder schlief er, fragt DEVwerft dich, sobald er mehr als zwei Stunden zu spät dran ist. Mit „Jetzt bauen“ geht es sofort los, mit „Auf später verschieben“ wählst du eine neue Zeit.
- **Anders überlegt?** Mit „Jetzt bauen“ wartest du nicht länger, mit „Andere Uhrzeit“ verschiebst du, mit „Anhalten“ sagst du ab. Auch einen angehaltenen Bau merkst du mit „Später weiterbauen“ vor.

Ist der Bau am Morgen nicht fertig, geht er weiter. Soll er nur nachts laufen, öffne unten „Für Neugierige“ und setze den Haken bei „Nur zu festen Zeiten von selbst arbeiten“. Bauen, Wünsche und die tägliche Pflege beginnen dann nur in dieser Zeit. Ein laufender Schritt wird noch fertig. Mit „Jetzt weiter“ geht es trotzdem sofort, bis die nächste Arbeitszeit beginnt.

Manche Anmeldungen erlauben keine Arbeit ohne dich. Dann sagt DEVwerft das gleich beim Vormerken.

### Gründlich oder ausgewogen

Mit Claude Code oder Codex wählst du unter „Wer baut?“, wie dein Produkt entsteht:

- **Gründlich** ist voreingestellt. Das gewohnte Modell deines Agenten macht alles.
- **Ausgewogen:** Schritte, die der Plan einfach nennt, baut ein kleineres Modell desselben Anbieters. Planen, Durchsehen und alles rund um Anmeldung und Sicherheit bleibt beim gewohnten.

Klappt ein einfacher Schritt nicht beim ersten Mal, übernimmt das gewohnte Modell. „Was bisher geschah“ nennt jeden Schritt, den ein kleineres gebaut hat. Ändern kannst du die Wahl jederzeit unter „Für Neugierige“, sie gilt ab dem nächsten Schritt.

- **Eigene Wahl:** Hast du selbst ein Modell gewählt, in DEVwerft oder in deinem Agenten, macht es weiter alle Schritte.
- **Grenze:** Ob „Ausgewogen“ bei dir etwas spart, ist noch nicht gemessen. Deshalb ist die Schätzung damit anfangs weiter. Welches Modell wie viel gebraucht hat, siehst du unter „Wofür bisher“.

## Während gebaut wird

- **Der Rechner muss an sein** und DEVwerft muss laufen. Das Fenster darf zu sein, und der Bildschirm darf ausgehen. Solange gebaut wird, schläft der Rechner am Netzteil nicht von selbst ein. Lass den Deckel offen. Mehr dazu unter [Mit Agenten arbeiten](04-agenten.md).
- Mit „Anhalten“ und „Weiter“ unterbrichst du, wann du willst. Fertiges bleibt gesichert.
- Ist das Kontingent deines Agenten aufgebraucht oder das Netz weg, wartet DEVwerft und macht von selbst weiter. Willst du nicht warten, etwa weil du dein Kontingent erweitert hast, klicke auf „Jetzt weiter“. Auch nach einem Neustart bleibt fertig, was schon geprüft ist. Hast du inzwischen selbst etwas geändert, beginnt nur die angefangene Aufgabe neu.
- **Nicht warten:** Hast du einen zweiten Agenten eingerichtet, kann er in dieser Pause weiterbauen. DEVwerft schlägt ihn dir vor und sagt dazu, ob das Geld kostet. Ein Klick unter „Nicht warten?“ genügt. Er bekommt dafür dein Projekt zu sehen. Sobald dein eigener Agent wieder kann, macht er mit dem nächsten Schritt weiter. Die Erlaubnis gilt auch für spätere Pausen. Geben oder zurücknehmen kannst du sie unter „Wenn ich hängen bleibe oder mein Kontingent leer ist“. Haben beide kein Kontingent mehr, geht es weiter, sobald der erste wieder frei ist.
- Nach einem Neustart geht es dort weiter, wo es aufgehört hat.
- **Ein Ordner, ein Bauplatz:** Solange gebaut wird, beginnen in diesem Projekt weder „Feature bauen“ noch eine schreibende freie Sitzung, und unter **Code → Git** wechselst du den Branch nicht. Arbeitet dort schon jemand, wartet dein Wunsch und beginnt danach von selbst. Parallele Agenten arbeiten nebenher, übernehmen kannst du ihre Arbeit in einer Pause oder am Ende.
- Manche Abos, etwa das von Kimi, erlauben nur Arbeit, bei der du dabei bist. Dann wartet DEVwerft nach einer Pause auf dich, und die tägliche Pflege des fertigen Produkts entfällt. Mehr dazu unter [Konten](08-anpassen.md).

## Wenn DEVwerft dich braucht

Das passiert nur selten. Oben steht dann „Ich brauche dich kurz“ und darunter, worum es geht:

- **Ein Teil klappt nicht:** DEVwerft hat dann schon die Ursache gesucht, es anders versucht und den Teil, wenn möglich, in kleinere zerlegt. Du siehst zwei Vorschläge, wie es weitergehen kann. Wähle einen und klicke auf „So versuchen“, oder gib einen eigenen Tipp. Du kannst den Teil auch weglassen und weiterbauen. Hast du mehrere Agenten eingerichtet, kann ein anderer diesen Teil übernehmen. Er bekommt dafür dein Projekt zu sehen. Soll das ohne Nachfrage gehen, erlaube es unter „Wenn ich hängen bleibe oder mein Kontingent leer ist“, vor dem Bau oder später beim Produkt.
- **Der Agent ist abgemeldet:** Melde dich gleich dort neu an und klicke auf „Weitermachen“. Bei anderen Agenten als Claude Code und Codex führt dich ein Klick ins Terminal.
- **Eine Grenze ist erreicht:** Das ist die Grenze für diesen Bau oder dein Monatsbudget. Ein neuer Wert ist schon eingetragen. Ändere ihn, wenn du magst, und klicke auf „Erhöhen und weitermachen“. Beim Monatsbudget kannst du auch bis zum nächsten Monat warten.
- **Passwörter in einer Datei:** Öffne die Datei und nimm sie heraus. Braucht dein Produkt sie, klicke auf „Nur auf meinem Rechner behalten“. DEVwerft sichert solche Dateien nicht, damit nichts versehentlich weitergegeben wird.
- **Dein Produkt braucht einen Zugangsschlüssel:** Trage ihn ein oder klicke auf „Ohne Schlüssel weitermachen“. Mehr dazu weiter unten bei „Zugangsschlüssel“.
- **Neues im Projekt:** Liegt dort etwas, das Agenten von selbst ausführen könnten, siehst du es dir mit „Ansehen und freigeben“ erst an.

Nennt ein Text einen Bereich, den die einfache Ansicht ausblendet, ist sein Name unterstrichen. Ein Klick darauf öffnet ihn.

### Zugangsschlüssel

Manche Dienste, etwa für Karten oder Übersetzungen, verlangen einen Schlüssel. Er ist wie ein Passwort für dein Produkt. DEVwerft nimmt lieber Dienste ohne Schlüssel. Geht das nicht, zeigt dir eine Karte, wofür er gebraucht wird, wo du ihn bekommst und ob er etwas kostet. Die Angaben stammen vom Agenten, sieh beim Dienst nach, was gerade gilt.

- **Eintragen:** Füge den Schlüssel in das Feld ein und klicke auf „Eintragen“. Er liegt dann im Schlüsselbund deines Rechners. Nur dein laufendes Produkt bekommt ihn, auch beim Ausprobieren am Handy. Der Agent bekommt ihn nie.
- **Später:** Mit „Ohne Schlüssel weitermachen“ wird dein Produkt trotzdem fertig und sagt an dieser Stelle, was fehlt.
- **Ändern:** Mit „Ersetzen“ und „Entfernen“ tauschst oder löschst du ihn. Öffne dein Produkt danach neu.
- **Warnung bei Seiten im Browser:** Läuft dein Produkt ganz im Browser, könnte jeder Besucher den Schlüssel lesen. Klicke dann auf „Dienst ohne Schlüssel verwenden“.

Stand schon einmal ein Schlüssel im Code, etwa bei einem mitgebrachten Projekt, zeigt dir die Karte „Verratene Schlüssel“, wie du ihn austauschst. Mehr dazu im Kapitel zur Pflege.

Schreibe Schlüssel nie in einen Wunsch oder Tipp, denn die liest der Agent. Beim Probelauf achtet DEVwerft darauf, dass der Schlüssel nicht im Browser ankommt. Beendest du die Begleitung, werden die Schlüssel des Produkts gelöscht.

## Wenn es fertig ist

- **Wünsche:** Unter „Was wünschst du dir noch?“ beschreibst du, was dazukommen oder anders werden soll. Der Weg beginnt dann im Kleinen von vorn.
- **Pflege:** Einmal am Tag sieht DEVwerft nach, ob alles sicher und aktuell ist. Macht eine Aktualisierung etwas kaputt, lässt es sie weg. Was dabei herauskam, steht im Pflegebericht.
- **Sicherung:** Ist dein erstes Produkt fertig, fragt DEVwerft einmal, ob es auf ein anderes Laufwerk sichern soll. So übersteht dein Produkt auch einen kaputten Rechner. Mehr dazu unter [Pflege](07-pflege.md).
- **Zurückgehen:** Unter „Gesicherte Stände“ holst du jeden früheren Stand zurück. Auch das lässt sich wieder umkehren.

### Pflegebericht

Nach jeder Prüfung steht hier, was DEVwerft getan hat und was offen ist. Der Bericht kostet nichts, dein Agent hat damit nichts zu tun.

- **Noch offen:** Klicke auf einen Punkt, dann liest du, was er bedeutet und ob du etwas tun musst.
- **Sicherheitslücke ohne Lösung:** Dein Produkt besteht zum Teil aus fremden Bausteinen. Wird in einem eine Lücke bekannt, gibt es manchmal noch keine reparierte Fassung. Dann steht sie hier, bis sie behoben ist.
- **Erneuert:** Welche Bausteine zuletzt eine neuere Fassung bekommen haben.
- **Geprüft:** Was beim letzten Mal wirklich nachgesehen wurde.
- **Grenze:** Ob eine Lücke dein Produkt tatsächlich betrifft, kann DEVwerft nicht sagen.

### Größerer Umbau

Fremde Bausteine erscheinen alle paar Jahre in einer grundlegend neuen Fassung. Dann reicht eine Aktualisierung nicht, dein Produkt muss angepasst werden. DEVwerft schlägt das höchstens einmal im Monat vor und nennt Grund, Dauer und Kosten.

- **Jetzt umbauen:** Dein Agent baut in einer Kopie um. Danach benutzt DEVwerft dort jede Funktion, die vorher geklappt hat. Nur wenn alles noch geht, wird das Ergebnis übernommen.
- **Später:** Drei Monate kommt kein Vorschlag, außer es wird eine neue Sicherheitslücke bekannt.
- **Unterbrochen:** Nach einer Nutzungsgrenze oder einem Neustart geht der Umbau von selbst am letzten fertigen Schritt weiter.
- **Klappt es nicht:** Dein Produkt bleibt, wie es ist. Mit „Noch einmal versuchen“ startest du einen neuen Anlauf.
- **Zurück:** Der Stand davor bleibt unter „Gesicherte Stände“.
- **Grenze:** Der Vorschlag kommt nur, wenn DEVwerft dein Produkt im Browser ausprobieren konnte, und nicht bei Übernommenem, das mit echten Einträgen bei einem Dienst arbeitet. Selten genutzte Sonderfälle siehst du dir nach dem Umbau besser selbst an.

### Per Klick ändern

Mit „Ändern per Klick“ öffnet sich dein Produkt groß in DEVwerft. Du zeigst auf das, was anders werden soll, und musst die Stelle nicht beschreiben.

1. Lass „Auswählen“ eingestellt und klicke auf einen Knopf, einen Text oder einen Bereich. Mit „Größeren Bereich wählen“ nimmst du das, was darum herum liegt.
2. Schreib deinen Wunsch dazu und klicke auf „Wunsch anheften“. So sammelst du bis zu zehn Wünsche, auch auf verschiedenen Seiten.
3. Schicke alle zusammen ab. Dein Agent bekommt zu jedem Wunsch ein Bild mit markierter Stelle und ändert nur diese Stellen.

- **Sofort ändern:** Viele Texte sowie Farben, Ecken und Schrift änderst du selbst, ohne Agent und ohne Kosten. Das neue Aussehen siehst du gleich, gespeichert wird es erst mit „Aussehen übernehmen“.
- **Überall gleich:** Eine Farbe gilt überall, wo dein Produkt sie benutzt. Soll nur eine einzige Stelle anders aussehen, hefte einen Wunsch an.
- **Andere Seiten:** Unter „Benutzen“ gehen Klicks und Tasten an dein Produkt. Du siehst eine Kopie ohne deine Einträge.
- **Zurück:** Jede Änderung ist ein eigener Stand unter „Gesicherte Stände“.
- **Grenze:** Setzt dein Produkt einen Text selbst zusammen oder steht er mehrfach da, geht es nur als Wunsch. Das steht dann dabei. Es braucht denselben Browser wie das Ausprobieren unten.

### Im Browser ausprobiert

Vor dem Fertigmelden öffnet DEVwerft dein Produkt unsichtbar in einem echten Browser und benutzt jede Funktion einmal, so wie du es tun würdest.

- **Bilder:** Du siehst die Startseite am Computer und auf dem Handy. Klicke auf eine Funktion, dann siehst du die einzelnen Schritte und je ein Bild vorher und nachher.
- **Was klappt, soll so bleiben:** Hat eine Funktion einmal geklappt, merkt sich DEVwerft die Schritte in deinem Projekt und spielt sie nach jeder Änderung wieder durch. Macht ein neuer Wunsch etwas Altes kaputt, fällt das auf, und der Agent repariert es.
- **Etwas soll anders gehen:** Schreib es als Wunsch. Nur ein Wunsch, der genau diese Funktion betrifft, ändert die gemerkten Schritte. Unter „Was bisher geschah“ steht dann, welcher es war.
- **Etwas klappt nicht:** Der Agent bessert bis zu dreimal nach. Bleibt eine Seite leer, wird das Produkt nicht fertig gemeldet. Klappt nur eine einzelne Funktion nicht, steht das offen da.
- **Sieht es noch aus wie vorher?** DEVwerft vergleicht die Startseite nach jeder Änderung mit dem Stand, der zuletzt fertig war. Sieht sie deutlich anders aus, stehen beide Bilder nebeneinander. Hast du das so gewollt, ist nichts zu tun. Liegen seit der Änderung Texte übereinander, repariert der Agent das von selbst. Uhrzeiten, Datum und Animationen zählen nicht. Verglichen wird, was ohne Scrollen zu sehen ist.
- **Lädt es schnell genug?** Unter den Bildern steht, wie viel die Startseite am Handy lädt und wie lange das bei langsamem Netz etwa dauert. Wird sie durch eine Änderung viel größer, bessert der Agent nach. Meist ist ein Bild zu groß, dann legt DEVwerft ihm eine kleinere Fassung bereit. Deine Einträge bleiben, wie sie sind.
- **Deine Daten:** Ausprobiert wird mit einem leeren Browser und ohne deine gespeicherten Einträge.
- **Kein Browser da:** Gebraucht wird Chrome, Chromium, Edge oder ein verwandter Browser. Fehlt er, holst du mit „Browser laden (rund 130 MB)“ einen kleinen nach, der nur dafür da ist.
- **Noch einmal:** Mit „Noch einmal ausprobieren“ startest du den Durchgang selbst. Bei der täglichen Pflege läuft er mit.
- **Grenze:** Manches lässt sich so nicht zeigen, zum Beispiel E-Mails, Downloads oder die Kamera. Das steht dann dabei.

### Am Handy ansehen

So hältst du dein Produkt gleich nach dem Bauen in der Hand, ohne es zu veröffentlichen.

1. Klicke unter „Am Handy ansehen“ auf „Code fürs Handy zeigen“. DEVwerft baut den letzten fertigen Stand und prüft ihn auf Passwörter.
2. Verbinde dein Handy mit demselben WLAN wie deinen Rechner.
3. Richte die Kamera auf den Code und tippe auf den Link.

- **Nur kurz und nur bei dir:** Dein Produkt ist 30 Minuten lang offen, nur in deinem Netz und nur mit dem Code. „Beenden“ schließt es sofort. Nutze es nur in Netzen, denen du vertraust, denn die Verbindung ist nicht verschlüsselt.
- **Eingaben:** Was du am Handy einträgst, bleibt dort. Beim nächsten Code beginnt es wieder leer.
- **Produkte mit eigener Datenbank:** Hast du schon Einträge, wählst du vorher „Leer anfangen“ oder „Mit einer Kopie meiner Einträge“. An deine echten Einträge kommt das Handy nie, und was du dort eingibst, ist nach dem Beenden weg. Der Code gilt nur für das erste Gerät. Mit „Neuer Code“ kommt ein anderes hinein, das bisherige ist dann ausgesperrt.
- **Produkte mit Anmeldung:** Am Handy beginnt es immer leer. Lege dort ein Konto zum Ausprobieren an und nimm ein neues Passwort, das du sonst nirgends benutzt.
- **Nach einer Änderung:** Beende die Freigabe und hole einen neuen Code, dann siehst du den neuen Stand.
- **Es klappt nicht:** Meist ist das Handy im Mobilfunknetz oder im Gast-WLAN, oder eine Firewall blockiert DEVwerft. Unter „Es klappt nicht?“ steht, was hilft.
- **Grenze:** Hat ein Agent dein Produkt mit einem ganz eigenen Server gebaut, lässt es sich so noch nicht ansehen. Kamera und Standort gehen erst, wenn dein Produkt online ist.

### Für alle bedienbar

Im selben Durchgang misst DEVwerft, ob auch Menschen mit schwachen Augen, ohne Maus, mit Vorleseprogramm oder auf dem Handy zurechtkommen.

- **Gemessen wird:** Lesbarkeit der Schrift im hellen und dunklen Aussehen, Größe der Knöpfe, Namen und Beschreibungen, und ob sich alles mit der Tabulatortaste erreichen lässt.
- **Etwas fällt auf:** Der Agent bessert bis zu zweimal nach, in einem kleinen Schritt nur dafür. Danach benutzt DEVwerft jede Funktion noch einmal. Klappt eine nicht mehr, wird der Versuch verworfen.
- **Etwas bleibt offen:** Dein Produkt wird trotzdem fertig. Klicke auf einen Eintrag, dann siehst du, wen es betrifft und wo es ist. Ist es dir wichtig, beschreibe es als Wunsch.
- **Grenze:** Eine Maschine findet nur einen Teil. „Was nur Menschen prüfen können“ zeigt dir, was du selbst ausprobieren solltest. Eine Bescheinigung nach dem Gesetz ist das nicht.

### Einträge ansehen und berichtigen

Hat dein Produkt eine eigene Datenbank, steht unter „Deine Einträge“, was darin gespeichert ist. So behebst du einen Tippfehler selbst, ohne Wunsch an den Agenten. Dein Produkt darf dabei laufen.

1. Klicke auf „Einträge ansehen“. Suche nach einem Wort oder klicke auf eine Spalte, um danach zu sortieren.
2. Klicke bei einem Eintrag auf „Ändern“, berichtige ihn und klicke auf „Speichern“. Im geöffneten Produkt siehst du die Änderung, sobald du die Seite neu lädst.
3. „Löschen“ zeigt dir vorher, was mit dem Eintrag noch verschwindet.

- **Sicher:** Vor der ersten Änderung hebt DEVwerft eine Kopie deiner Daten auf, danach höchstens alle 15 Minuten eine neue. Mit „Frühere Daten zurückholen“ kommst du dorthin zurück. Was seit der Kopie dazukam, ist dann ebenfalls weg.
- **Regeln:** Was dein Produkt in der Datenbank nicht erlaubt, geht auch hier nicht. Regeln, die nur auf der Seite selbst stehen, kennt DEVwerft nicht.
- **Privat:** Einträge bleiben an diesem Rechner und stehen nie in einem Auftrag an den Agenten. Passwörter und Anmeldungen zeigt DEVwerft nicht an, von Konten höchstens die E-Mail-Adresse als Besitzer eines Eintrags.
- **Grenze:** Einträge auf deinem Server oder im Browser siehst du hier nicht. Verweise auf andere Einträge, Dateien und sehr lange Texte lassen sich nur ansehen.

### Einen Stand merken

Unter „Für Neugierige“ stehen alle gesicherten Stände deines Produkts.

- **Benennen:** Klicke auf „Benennen“ und gib dem Stand einen Namen, zum Beispiel „Vor dem Sommerfest“. Damit ist er auch gemerkt.
- **Merken:** Mit ☆ merkst du dir einen Stand ohne Namen. Gemerkte stehen oben.
- **Was bleibt:** DEVwerft zeigt die letzten 50 Stände. Gemerkte bleiben zusätzlich erhalten, samt der Kopie deiner Einträge von damals, falls dein Produkt eine Datenbank hat. Beim Zurückgehen steht sie zur Wahl.
- **Startbild:** Nach jedem Probelauf bekommt der aktuelle Stand ein kleines Bild der Startseite. Stände, die nie im Browser vorgeführt wurden, haben keins.
- **Veröffentlicht:** Was du über DEVwerft online gestellt hast, ist von selbst gekennzeichnet.

### Zurück zu einem früheren Stand

1. Halte an, falls gerade gebaut wird, und klappe „Für Neugierige“ auf.
2. Klicke beim gewünschten Stand auf „Hierhin zurück“. Noch ändert sich nichts.
3. Du siehst, welche Schritte danach nicht mehr dabei sind. Lass sie im Plan, dann baut „Weiter“ sie neu, oder nimm sie ganz heraus.
4. Hat dein Produkt eine Datenbank, wählst du, welche Daten gelten. Passen die jetzigen zu dem Stand, bleiben sie. Sonst schlägt DEVwerft eine Kopie von damals vor.

DEVwerft hebt vor jedem Schritt eine Kopie deiner Einträge auf, an einem Ort, den Agenten nicht erreichen. Unter Windows gilt das, sobald du den [Schutz eingerichtet](10-datenschutz.md) hast. Ändert ein Schritt die Datenbank, probiert DEVwerft das zuerst an einer Kopie aus. Gingen dabei Einträge verloren, kommt der Schritt nicht in dein Produkt.

Sind Einträge verschwunden, obwohl das Produkt stimmt? Dann klicke beim aktuellen Stand auf „Daten zurückholen“. Beende dein Produkt vorher.

### Als Vorlage nutzen

Du brauchst so etwas noch einmal, nur etwas anders? Aus der Liste für den Sportverein wird eine für den Chor.

1. Klicke unter „Als Vorlage nutzen“ auf „Produkt kopieren“ und gib der Kopie einen Namen.
2. Schreib dazu, was anders sein soll. Lässt du das Feld leer, bekommst du ein genaues Abbild.
3. Klicke auf „Kopie anlegen“. DEVwerft öffnet die Kopie, prüft sie einmal und setzt deinen Wunsch um.

- **Eigenständig:** Die Kopie hat ihren eigenen Ordner und Verlauf. Was du an ihr änderst, berührt das Original nicht, und umgekehrt.
- **Bleibt beim Original:** Deine Einträge, Zugangsschlüssel, gesicherten Stände und die Veröffentlichung. Braucht die Kopie einen Schlüssel, trägst du ihn dort neu ein.
- **Der Name** ändert sich im Titel und in der Überschrift. Steht der alte noch woanders, schreib es als Wunsch.
- **Wann es geht:** Sobald dein Produkt fertig ist und kein Wunsch mehr wartet. Kopiert wird der letzte gesicherte Stand.

## Online stellen

Mit „Veröffentlichen“ bekommt dein Produkt eine Adresse im Internet, die du weitergeben kannst.

1. Wähle, wo es stehen soll: in deinem eigenen Konto bei Netlify, auf deinem Webspace (er muss SFTP können) oder als Ordner zum Selbst-Hochladen.
2. DEVwerft baut die Seite auf deinem Rechner und prüft sie auf Passwörter und offene Daten.
3. Du siehst die Adresse und mögliche Hinweise, zum Beispiel ein fehlendes Impressum. Erst „Jetzt online stellen“ überträgt etwas.

- **Neue Fassung:** Hat sich dein Produkt verändert, erscheint „Neue Fassung veröffentlichen“. Von selbst geht nichts online, außer du erlaubst es für Sicherheitskorrekturen. Mehr dazu steht weiter unten.
- **Prüfung danach:** DEVwerft öffnet deine Seite an der echten Adresse und probiert die wichtigste Funktion aus. Einträge legt es dabei nie an. Klappt es zweimal nicht, kommt die vorige Fassung zurück, und du liest, woran es lag. Mit „Reparieren lassen“ gibst du das gleich weiter. Lief auch die vorige nicht oder war noch nichts online, bleibt die neue. Eine kurze Störung im Netz löst kein Zurück aus.
- **Trotzdem online:** Kam eine Fassung zurück und willst du sie dennoch, setz beim nächsten Veröffentlichen den Haken bei „Online lassen, auch wenn die Prüfung wieder scheitert“.
- **Frühere Fassung:** Unter „Frühere Fassungen und Einstellungen“ holst du sie mit „Wieder online stellen“ zurück. Dort nimmst du die Seite auch offline.
- **Grenze:** Zu Netlify oder auf den Webspace geht nur, was vollständig im Browser läuft. Produkte mit Anmeldung brauchen einen eigenen Server, siehe unten.
- **Lizenzen:** Viele fremde Bausteine verlangen, dass ihr Lizenztext dabei ist. DEVwerft legt der gebauten Seite deshalb die Datei `third-party-licenses.txt` bei. Bringt ein Baustein weitere Pflichten mit, steht vor dem Veröffentlichen ein Hinweis da. Er hält dich nicht auf und ist keine Rechtsberatung.
- **Stückliste:** Unter „Stückliste“ speicherst du eine Datei mit allen fremden Bausteinen der veröffentlichten Fassung, zum Beispiel für einen Kunden. Online geht sie nicht mit.

### Erst als Entwurf zeigen

Die Familie soll die neue Fassung ansehen, bevor alle sie bekommen? Klicke vor dem Veröffentlichen auf „Erst als Entwurf zeigen“. Der Entwurf bekommt einen eigenen Link, und alle anderen sehen weiter die bisherige Fassung.

- **Wer ihn sieht:** Jeder, der den Link hat. Er lässt sich nicht erraten, und Suchmaschinen sind gebeten, ihn nicht aufzunehmen. Ein Passwort hat er nicht.
- **„So übernehmen“:** Veröffentlicht genau das, was der Entwurf zeigt, auch wenn dein Produkt sich inzwischen verändert hat. Vorher siehst du alles noch einmal und gibst dein Okay. Der Link verschwindet danach.
- **„Verwerfen“:** Löscht den Entwurf im Internet. DEVwerft sieht nach, ob er wirklich weg ist.
- **Gleiche Einträge:** Auf deinem Webspace sieht jemand, der deine Seite schon benutzt, im Entwurf dieselben Einträge. Nutzt dein Produkt eine Datenbank im Netz, gilt das für alle. Was dort geändert wird, ist auch auf der Seite geändert. Die Karte sagt dir, wenn das so ist.
- **Grenze:** Auf dem Webspace liegt der Entwurf in einem Unterordner. Manche Seiten finden dort ihre Dateien nicht, dann bietet DEVwerft an, das ändern zu lassen. Bei Netlify geht ein Entwurf nicht, solange deine Seite offline genommen ist, und nach 30 Tagen löscht Netlify ihn selbst.

### Wenn du den Link teilst

Schickst du die Adresse per WhatsApp, Signal oder E-Mail weiter, erscheint dort meist eine kleine Vorschau. Vor dem Veröffentlichen zeigt dir DEVwerft unter „So sieht dein Link beim Teilen aus“, was andere sehen: Titel, ein Satz und ein Bild.

- **Was dein Produkt selbst angibt, gilt.** DEVwerft ergänzt nur, was fehlt, und nur in der Fassung, die online geht.
- **Der Satz:** Er kommt aus der Beschreibung deiner Seite, sonst aus dem Text direkt unter der Überschrift. Steht dort nichts Passendes, denkt sich DEVwerft nichts aus, sondern sagt es dir.
- **Das Bild:** Es zeigt deine Startseite so, wie ein neuer Besucher sie sieht. Was du auf deinem Rechner eingetragen hast, ist nicht darauf. Findet DEVwerft keinen Browser, erscheint das Symbol deines Produkts.
- **Verweise ins Leere:** Führt ein Verweis zu einer eigenen Seite oder Datei, die es nicht gibt, steht er vor dem Veröffentlichen im selben Fenster. Mit „Als Wunsch vormerken“ lässt du das beheben. Dort steht auch, wenn die Sprache der Seite oder bei Netlify eine eigene Seite für vertippte Adressen fehlt. Veröffentlichen kannst du trotzdem.
- **Nicht in Suchmaschinen:** Mit „Suchmaschinen bitten, die Seite nicht aufzunehmen“ bleibt die Seite aus Google und den meisten anderen heraus. Das ist eine Bitte und kein Schutz: Wer die Adresse hat, sieht die Seite. Später änderst du es unter „Frühere Fassungen und Einstellungen“ mit „Das ändern“.
- **Grenze:** Hast du den Link schon einmal verschickt, zeigen manche Dienste noch eine Weile die alte Vorschau. Entwürfe und Ordner zum Selbst-Hochladen bekommen kein Bild. Andere Seiten im Netz und Sprungmarken innerhalb einer Seite prüft DEVwerft nicht.

### Als App auf dem Startbildschirm

Jede veröffentlichte Fassung bringt einen Namen und ein Symbol mit. Der Name kommt aus dem Titel deiner Seite, das Symbol zeigt den ersten Buchstaben in deiner Hauptfarbe. Hat dein Produkt schon ein eigenes Symbol als quadratisches PNG ab 180 Pixeln, gilt das.

1. Klicke neben der Adresse auf „Aufs Handy holen“ und scanne den Code.
2. **iPhone:** Tippe in Safari auf „Teilen“ und dann auf „Zum Home-Bildschirm“.
3. **Android:** Öffne in Chrome das Menü und wähle „Zum Startbildschirm hinzufügen“.

Das geht nur mit einer Adresse, die mit `https://` beginnt.

### Ohne Internet

Wer deine veröffentlichte Seite einmal besucht hat, kann sie danach auch ohne Internet öffnen, zum Beispiel die Einkaufsliste im Keller des Supermarkts. Du musst dafür nichts einstellen. Ob es bei deinem Produkt klappt, steht vor dem Veröffentlichen im Fenster mit der Adresse.

- **Neue Fassung:** Mit Internet erscheint immer die neueste Fassung. Antwortet das Netz drei Sekunden lang nicht, öffnet sich die zuletzt gespeicherte.
- **Offline genommen:** Bei früheren Besuchern verschwindet die Seite, sobald sie sie das nächste Mal mit Internet aufrufen.
- **Grenze:** Es braucht eine Adresse mit `https://`. Gespeichert werden höchstens 20 MB. Was dein Produkt von fremden Adressen lädt, etwa Wetterdaten, fehlt ohne Internet. Produkte mit Anmeldung brauchen immer eine Verbindung. Manche Browser löschen den Speicher, wenn jemand die Seite wochenlang nicht öffnet.

### Produkte mit Anmeldung

Sie brauchen einen eigenen Server im Internet. Den mietest du bei einem Anbieter, am besten mit Debian oder Ubuntu und sonst leer. Dazu legst du dort eine Adresse an, die auf den Server zeigt, zum Beispiel `notizen.example.de`.

1. Klicke auf „Veröffentlichen“ und wähle „Auf meinem eigenen Server“. Trage ein, was dir der Anbieter geschickt hat: Server, Benutzername und Passwort.
2. DEVwerft zeigt den Schlüssel, mit dem sich der Server ausweist. Vergleiche ihn, wenn dein Anbieter ihn anzeigt, und klicke auf „Ja, das ist mein Server“. Danach geht dein Passwort nur noch an genau diesen Server.
3. Du siehst, was auf dem Server fehlt oder im Weg ist. Fehlt Docker, richtet DEVwerft es mit „Docker jetzt einrichten“ ein.
4. Gib dein Okay. DEVwerft überträgt dein Produkt, startet es und wartet auf die sichere Verbindung. Beim ersten Mal dauert das einige Minuten.
5. Gibt es auf deinem Rechner schon Einträge, wählst du dabei, womit es auf dem Server beginnt: mit diesen Einträgen oder leer. Mit den Einträgen gehen auch deine Konten und Passwörter mit.
6. Beginnt es leer, hol dir mit „Link für ein neues Konto“ dein erstes Konto. Alle anderen lädst du danach im Produkt selbst ein. Fehlt der Knopf nach dem ersten Mal, legst du dein Konto direkt an.

- **Neue Fassung:** DEVwerft probiert sie auf dem Server zuerst mit einer Kopie der Einträge aus. Startet sie nicht, bleibt die bisherige. Klappt sie danach im Internet nicht, kommt die bisherige zurück. Einträge gehen dabei nicht verloren. Beim Wechsel ist dein Produkt einige Sekunden nicht zu erreichen.
- **Anderes auf dem Server:** Das fasst DEVwerft nicht an. Benutzt schon ein anderes Programm die Ports 80 oder 443, sagt es dir vorher, welches. Mehrere Produkte aus DEVwerft teilen sich einen Server, jedes mit eigener Adresse.
- **Zugangsschlüssel und E-Mails:** Zugangsschlüssel gehen aus dem Schlüsselbund mit. Hast du einen geändert, klicke unter „Frühere Fassungen und Einstellungen“ auf „Noch einmal übertragen“. Für E-Mails steht in `E-MAILS.md`, was du auf dem Server einträgst.
- **Offline nehmen:** Die Einträge bleiben auf dem Server und sind beim nächsten Veröffentlichen wieder da.
- **Umzug:** Trägst du einen neuen Server ein, kannst du dort mit der letzten Kopie vom bisherigen beginnen. Vorhandene Einträge auf einem Server ersetzt DEVwerft beim Veröffentlichen nie.
- **Grenze:** Es geht nur mit einem Passwort, nicht mit einem SSH-Schlüssel. Will der Server zuerst ein neues Passwort, setze es bei deinem Anbieter. Docker richtet DEVwerft auf Debian, Ubuntu, Fedora und CentOS ein. Sehr kleinen Servern reicht der Arbeitsspeicher manchmal nicht.

Lieber von Hand? Wähle „Ich lade es selbst hoch“. Du bekommst einen Ordner und die Befehle, mit denen du ihn auf dem Server startest und dein erstes Konto anlegst. Zugangsschlüssel sind nicht dabei, wie du sie einträgst, steht in `ZUGANGSSCHLUESSEL.md`. Ein so gestartetes Produkt übernimmt DEVwerft später nicht, halte es vorher an.

**Kopien der Einträge:** Dein Server legt jeden Tag eine Kopie an und prüft sie. Einmal am Tag kommt eine auch auf deinen Rechner, solange DEVwerft läuft. Unter „Einträge auf dem Server“ siehst du mit „Kopien ansehen“ alle.

- **Zurückholen:** Klicke neben einer Kopie auf „Zurückholen“ und bestätige mit „Jetzt zurückholen“. Der Server probiert sie zuerst aus und hebt den jetzigen Stand auf. Den kannst du genauso zurückholen. Dein Produkt ist kurz nicht zu erreichen, und alle melden sich neu an.
- **Was bleibt:** Auf dem Server bleiben die Kopien der letzten 7 Tage und je eine aus den 4 Wochen davor, dazu die letzten 3 Stände von vor dem Zurückholen oder vom Rechner. Auf deinem Rechner bleiben höchstens 30. Ältere verschwinden von selbst.
- **Nur auf dem Server:** In den Kopien stehen auch die Einträge und E-Mail-Adressen der anderen. Willst du sie nicht auf deinem Rechner haben, nimm das Häkchen bei „Einmal am Tag auch eine Kopie auf diesen Rechner holen“ weg und klicke auf „Kopien auf diesem Rechner löschen“. Geht der Server verloren, sind dann auch die Kopien weg.
- **Grenze:** Dein Rechner und der Server gleichen sich nicht ab. Was du an einem Ort einträgst, erscheint am anderen nicht. Steht dein Produkt schon länger auf dem Server, beginnen die Kopien mit der nächsten Veröffentlichung.

Ein Produkt mit Datenbank, aber ohne Anmeldung bleibt auf deinem Rechner, weil sonst jeder an deine Einträge käme. „Anmeldung einbauen lassen“ gibt das als Wunsch an deinen Agenten.

### Kommen Fremde an deine Daten?

Speichert dein Produkt Daten außerhalb des Browsers, sieht DEVwerft vor dem Veröffentlichen nach, was ein Unbekannter und was ein zweiter Nutzer zu sehen bekommt.

- **Etwas ist offen oder unklar:** Du liest, worum es geht. „Reparieren lassen“ gibt es als Wunsch an deinen Agenten. Online geht es nur, wenn du „Ich weiß das und möchte es trotzdem so.“ ankreuzt.
- **Datenbank im Netz:** DEVwerft liest zuerst nur die Regeln in deinem Projekt. Mit „Das ist meine, sieh nach“ fragt es die Datenbank selbst, nur lesend.
- **Produkt mit Anmeldung:** DEVwerft startet eine Kopie mit leerer Datenbank und probiert mit Testkonten aus, ob jemand an Einträge kommt, die nicht mit ihm geteilt sind. Deine eigenen Einträge sind dabei nie im Spiel.
- **Anderer eigener Server:** Öffne dein Produkt vorher mit „Ansehen“, damit DEVwerft nachsehen kann. Dafür legt es dort und in einer Datenbank auf deinem Rechner ein Testkonto an, dessen Name mit `fremdenblick` beginnt.
- **Grenze:** Geprüft werden Supabase, dein eigener Server und Dateien der Seite. Bei anderen Diensten, etwa PocketBase, sagt DEVwerft, dass es nicht nachsehen kann. Eine Garantie ist die Prüfung nicht.

### Sicher auch im Netz

Die tägliche Pflege hält dein Produkt auf deinem Rechner aktuell. Im Internet läuft aber die Fassung, die du zuletzt veröffentlicht hast. DEVwerft vergleicht deshalb auch sie zweimal am Tag mit der Liste bekannter Sicherheitslücken, „Jetzt vergleichen“ tut es sofort. Das Ergebnis steht unter „Ist die Fassung im Netz sicher?“.

- **Lücke gefunden:** DEVwerft zieht die Pflege vor, baut die reparierte Fassung des Bausteins ein und prüft dein ganzes Produkt. Willst du nicht warten, klicke auf „Jetzt einbauen und prüfen“.
- **Korrektur bereit:** Dann steht sie unter **Wartet auf dich** und bei deinem Produkt. „Korrektur ansehen und online stellen“ zeigt dir alles wie bei jeder neuen Fassung, erst danach geht sie online.
- **Was zählt:** Nur fremde Bausteine, die bei deinen Besuchern ankommen. Werkzeuge, die bloß beim Bauen helfen, lösen keinen Alarm aus. Ist sich DEVwerft nicht sicher, zählt ein Baustein mit.
- **Ohne Nachfrage:** Mit „Sicherheitskorrekturen künftig ohne Nachfrage veröffentlichen“ gehen solche Korrekturen von selbst online. Der Schalter gilt nur für dieses Produkt und ist erst einmal aus. Er greift nur, wenn sich seit der Fassung im Netz allein fremde Bausteine geändert haben, alle Prüfungen bestanden sind und Fremde an keine Daten kommen. Auch Bausteine ohne Lücke können dabei neuer werden. Läuft die neue Fassung im Netz nicht, kommt die vorige zurück. In allen anderen Fällen fragt dich DEVwerft und sagt, warum.
- **Eigener Server:** Dorthin geht nie etwas von selbst, den Schalter gibt es dort nicht. Hast du dein Produkt von Hand hingebracht, wird das zuletzt ausgegebene Paket verglichen, sobald die Adresse eingetragen ist. „Korrektur für den Server ausgeben“ legt die neue Fassung dann in einen Ordner.
- **Schädlicher Baustein:** Ist einer als Schadsoftware gemeldet, erfährst du es sofort, auch ohne Korrektur. Nimm dein Produkt dann offline, bis er ersetzt ist.
- **Grenze:** Verglichen wird nur, solange DEVwerft läuft. Bausteine, die deine Seite erst beim Öffnen von einer fremden Adresse lädt, sieht DEVwerft nicht.

### Läuft es noch?

Ist dein Produkt online, sieht DEVwerft alle 15 Minuten nach, ob es erreichbar ist und ob wirklich deine Seite erscheint. Stimmt etwas nicht, steht es unter **Wartet auf dich** und bei deinem Produkt, zusammen mit dem, was hilft. Ist es behoben, verschwindet die Meldung von selbst.

- **Nur solange DEVwerft läuft:** Ist dein Rechner aus, merkt niemand einen Ausfall, außer du richtest den Wächter auf deinem Server ein, siehe unten. „Jetzt nachsehen“ prüft sofort.
- **Zertifikat:** Läuft es bald ab oder gilt es nicht mehr, erfährst du es, bevor Browser deine Besucher warnen.
- **Domain:** Unter „Was ich beobachte“ schaltest du ein, dass DEVwerft auch nach dem Ablaufdatum der Domain fragt. Manche Endungen, zum Beispiel `.de`, haben kein öffentliches Datum.
- **Nicht erreichbar:** DEVwerft sagt dir, woran es liegt, soweit es das erkennt: an deiner Adresse, an einer Störung beim Anbieter oder an fehlenden Dateien. Fehlen nur die Dateien, überträgt „Letzte Fassung wieder online stellen“ sie nach deinem Okay noch einmal.
- **Von Hand gestartet:** Trage nach dem ersten Start die Adresse deines Produkts ein und klicke auf „Adresse beobachten“.
- **Fehler im Betrieb:** Produkte mit Anmeldung zählen in ihrer Datenbank, wenn etwas abstürzt: Art, Stelle im Code und Adresse, nie Eingaben oder Konten. Mit „Fehler reparieren lassen“ stellt dein Agent den Fehler mit einem Test nach, behebt ihn und prüft das ganze Produkt. Danach steht dort „Die Korrektur liegt bereit“, mit einem Knopf, der die neue Fassung auf deinen Server bringt oder als Ordner ausgibt. Die Meldung endet, sobald sie dort läuft.
- **Von selbst reparieren:** Unter „Was ich beobachte“ schaltest du ein, dass der Agent damit ohne Nachfrage beginnt. Das verbraucht dein Kontingent und ist deshalb erst einmal aus. Je Fehler versucht er es höchstens zweimal, dein Budget und deine Arbeitszeiten gelten. Online geht nie etwas ohne deinen Klick.
- **Fehlalarm:** Hat dein Rechner kein Internet, zählt das nicht als Ausfall. Ist dein Anschluss nur teilweise gestört, kann es so aussehen. DEVwerft versucht es deshalb mehrmals, bevor es sich meldet.

### Wächter auf deinem Server

Hat DEVwerft dein Produkt auf deinen eigenen Server gebracht, kann dort ein kleiner Wächter aufpassen, auch wenn dein Rechner aus ist. Er sieht alle 30 Sekunden nach.

1. Trage bei „Läuft es noch?“ unter „Wächter auf deinem Server“ deine E-Mail-Adresse ein und klicke auf „Wächter einrichten“.
2. Damit er schreiben kann, braucht dein Server ein Postfach. Wie du es einträgst, steht in der Datei `E-MAILS.md` in deinem Projekt. Klicke danach auf „Noch einmal übertragen“.
3. Mit „Probe-E-Mail schicken“ siehst du, ob die Nachricht ankommt.

- **Bei einer Störung:** Antwortet dein Produkt nicht mehr, startet er es einmal neu. Läuft es danach wieder, schreibt er dir das. Hilft es nicht, sagt er nach etwa zehn Minuten Bescheid. Je Störung kommt höchstens eine E-Mail, weitere kurze Ausfälle am selben Tag stehen nur in DEVwerft.
- **Was er gesehen hat:** DEVwerft holt den Verlauf, wenn du dich verbindest oder auf „Verlauf holen“ klickst, sonst alle sechs Stunden.
- **Sicherheit:** Um dein Produkt neu zu starten, braucht er auf dem Server volle Rechte über Docker. Von außen ist er nicht zu erreichen, und Code aus deinem Produkt läuft in ihm nicht.
- **Ausschalten:** Das geht unter „Wächter ändern oder ausschalten“. Nimmst du dein Produkt offline, verschwindet er von selbst.
- **Grenze:** Fällt der ganze Server aus, kann der Wächter nichts melden. Adresse und Zertifikat prüft weiterhin nur DEVwerft von deinem Rechner aus.

### Was andere melden

Neue Produkte mit Anmeldung haben einen Knopf „Etwas stimmt nicht“. Wer angemeldet ist, schreibt dort, was nicht klappt. DEVwerft holt die Meldungen etwa stündlich von deinem Server ab, „Jetzt nachsehen“ holt sie sofort. Du findest sie bei deinem Produkt unter „Rückmeldungen“ und als Hinweis unter **Wartet auf dich**. Meldungen zur selben Sache stehen zusammen.

- **Als Wunsch übernehmen:** Erst damit bekommt dein Agent die Meldung. Schreib dazu, was er ändern soll, wenn du es genauer weißt. Danach bringst du die neue Fassung auf deinen Server.
- **Abhaken:** Die Meldung verschwindet, am Produkt ändert sich nichts.
- **Wer was sieht:** Du siehst Text, Seite und Zeit, aber nicht, von wem die Meldung kommt. Das und dass ein KI-Dienst den Text bekommen kann, steht im Produkt über dem Knopf zum Abschicken.
- **Versteckte Anweisungen:** Enthält eine Meldung Text, den man beim Lesen nicht sieht, entfernt DEVwerft ihn und zeigt ihn dir.
- **Grenzen:** Fünf Meldungen am Tag je Konto, höchstens 1000 Zeichen. Nach 30 Tagen löscht das Produkt sie. Stört jemand, sperrst du das Konto, dann verschwinden auch seine Meldungen.
- **Voraussetzung:** Dein Produkt läuft aus dem Paket, das DEVwerft angelegt hat, und du hast seine Adresse eingetragen. Sonst liest niemand mit, und der Knopf fehlt.

## Gut zu wissen

- Dein Produkt liegt als normaler Ordner auf deinem Rechner. Den Ort siehst du unter „Für Neugierige“.
- „Mein Produkt“ stellt nichts von selbst ins Internet und überträgt nichts zu einem Git-Dienst.
- Der Agent schickt deine Beschreibung und Teile des Codes an das Modell, das du nutzt. Mehr dazu unter [Datenschutz](10-datenschutz.md).
- „Begleitung beenden“ lässt dein Produkt, wie es ist. DEVwerft baut und pflegt es dann nur nicht mehr.
