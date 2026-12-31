# Changelog

Alle nennenswerten Änderungen an diesem Projekt.

## [Unveröffentlicht]

### Neue Funktionen

- **Harmlose Updates verschwinden von allein:** Erlaubst du es für ein Projekt, führt der Autopilot seine eigenen Update-Vorschläge selbst zusammen: nur kleine Versionssprünge, nur bei grüner CI und nie an einer verlangten Freigabe vorbei. Wird die CI danach rot, liegt die Rücknahme als Vorschlag bereit, und er hört damit auf, bis du es wieder einschaltest. Sonst steht im Verlauf, worauf ein Vorschlag wartet. Ab Werk ist das aus, mit Bitbucket geht es nicht.
- **Umstellungen nach einem Neustart fortsetzen:** Stromausfall, Neustart oder Nutzungsgrenze werfen eine lange Umstellung auf eine neue Hauptversion nicht mehr an den Anfang zurück. Mit „Jetzt fortsetzen“ bleiben fertige Schritte fertig, nur der angefangene beginnt neu. Hat sich der Hauptbranch inzwischen geändert, wird zuerst abgeglichen. Der größere Umbau in „Mein Produkt“ geht von selbst dort weiter.
- **Angefangenes aus Baukästen weiterbauen:** Du hast bei Lovable, Bolt, Base44 oder Firebase Studio angefangen? „Mein Produkt“ nimmt dein Projekt jetzt als ZIP-Datei, Ordner oder Git-Adresse. DEVwerft erkennt, was es ist, und sagt dir, was beim fremden Dienst bleibt und welche Angaben fehlen. Dann prüft es den mitgebrachten Stand und baut deinen Wunsch ein. Gearbeitet wird nur in einer eigenen Kopie, dein Original bleibt, wie es ist.
- **Veröffentlichte Seiten ohne Internet:** Wer deine Seite einmal besucht hat, kann sie danach auch ohne Internet öffnen. Neue Fassungen erscheinen, sobald wieder Internet da ist. Nimmst du die Seite offline, verschwindet sie bei Besuchern mit dem nächsten Aufruf. Das gilt ab der nächsten Fassung, die du veröffentlichst.
- **Der Rechner bleibt beim Arbeiten wach:** Solange Agenten arbeiten, schläft dein Rechner nicht mehr von selbst ein, auch nicht über Nacht. Der Bildschirm darf ausgehen. Wartet alles auf dich oder läuft der Rechner auf Akku, gilt deine übliche Einstellung. Ausschalten kannst du es unter „Einrichtung“.
- **Listen aus Excel in dein Produkt:** Neue Produkte mit Datenbank oder Anmeldung lesen Tabellen als CSV-Datei ein. Du siehst vorher, welche Spalte wohin kommt und welche Zeile nicht stimmt. Übernommen wird alles oder nichts. Umgekehrt speicherst du deine Einträge jederzeit als Tabelle für Excel.
- **Lizenzen der Pakete:** Unter „Repo-Pflege“ im Reiter „Abhängigkeiten“ siehst du, welche fremden Bausteine unproblematisch sind, welche Pflichten mitbringen und wo die Lizenz unklar ist. Gebauten Seiten liegen die Lizenztexte beim Veröffentlichen bei, für andere Programme speicherst du sie als Datei. Das ist ein Hinweis und keine Rechtsberatung, und es blockiert nichts.
- **Neues Produkt vom Handy beginnen:** Unterwegs eine Idee? Schreib sie in der Begleiter-App auf oder sprich sie ein, häng bis zu drei Fotos oder eine Skizze an und schick sie ab. Dein Rechner legt das Projekt an und malt das Bild vom Produkt, gebaut wird erst nach deiner Bestätigung. Reißt die Verbindung ab, entsteht trotzdem kein zweites Projekt. Am Rechner schaltest du es unter „Handy“ ein.
- **Werkzeuge bleiben aktuell:** Git, Node.js, Claude Code und Codex erneuert DEVwerft jetzt selbst, wenn es sie installiert hat. Bisher blieben sie für immer auf dem ersten Stand, auch mit bekannten Sicherheitslücken. Getauscht wird nur, wenn nichts läuft. Startet eine neue Fassung auf deinem Rechner nicht, bleibt die alte. Was du selbst installiert hast, bleibt unberührt.
- **Zufällige Testfehler:** Wird die CI rot, startet DEVwerft die roten Prüfungen zuerst einmal neu. Werden sie grün, war es Zufall, und kein Agent ändert etwas. War ein Test dreimal zufällig rot, schlägt DEVwerft vor, ihn reparieren zu lassen, ohne ihn abzuschalten.
- **Pflegebericht:** „Mein Produkt“ sagt dir nach jeder Prüfung in einfachen Worten, was nachgesehen wurde, was erneuert ist und was offen bleibt. Hat ein fremder Baustein eine Sicherheitslücke, für die es noch keine Lösung gibt, steht sie jetzt dort, mit dem, was sie bedeutet, bis sie behoben ist. Bisher hieß es dann trotzdem „alles sicher und aktuell“.
- **Einträge ansehen und berichtigen:** Hat dein Produkt eine eigene Datenbank, zeigt „Mein Produkt“ unter „Deine Einträge“, was darin steht. Du suchst, sortierst, änderst einen Tippfehler selbst oder löschst einen Eintrag, auch während das Produkt läuft. Vor der ersten Änderung hebt DEVwerft eine Kopie deiner Daten auf. Passwörter und Anmeldungen bleiben verborgen, und an den Agenten geht nichts davon.
- **Automationen in einem Satz:** Schreib „Jeden Montag um 8 die offenen Fragen zusammenfassen“, mehr braucht es nicht. DEVwerft zeigt dir, wie es den Satz verstanden hat, und nennt die nächsten drei Termine, bevor du speicherst. Ist etwas unklar, fragt es nach, statt eine Uhrzeit zu raten. Dazu gibt es zwölf Vorlagen.
- **Automationen reagieren auf mehr:** Eine Automation kann jetzt auch laufen, wenn dein Produkt gestört oder wieder da ist, ein Pull Request zusammengeführt wurde, eine neue Version erscheint, die Repo-Pflege fertig ist oder eine andere Automation ihren Bericht geschrieben hat. Auch einmal im Monat geht, zum Beispiel am letzten Tag. Jedes Ereignis zählt genau einmal, auch nach einem Neustart. Höchstens drei Automationen folgen aufeinander.
- **Der Wochenbericht fällt nicht mehr aus:** War das Kontingent deines Agenten gerade aufgebraucht, beginnt eine Automation einmal neu, sobald es wieder frei ist, auch nach einem Neustart von DEVwerft. Kommt der nächste Termin vorher, gilt der. Mit „Doch nicht“ sagst du es ab.
- **DEVwerft merkt, was du immer wieder aufträgst:** Gibst du an mindestens drei Tagen denselben Auftrag, schlägt DEVwerft eine Automation dafür vor, mit ausgefülltem Formular und passender Uhrzeit. Höchstens ein Vorschlag kommt in der Woche, und was du ablehnst, kommt nicht wieder. Verglichen wird nur auf deinem Rechner, ohne Agent. Abschalten kannst du das unter „Wartet auf dich“.
- **Weiterbauen statt warten:** Ist das Kontingent deines Agenten aufgebraucht, baut in „Mein Produkt“ ein anderer eingerichteter Agent weiter, wenn du es erlaubst. DEVwerft schlägt ihn in der Pause vor und sagt, ob das Geld kostet. Sobald dein eigener Agent wieder kann, macht er weiter. Haben beide kein Kontingent mehr, geht es weiter, sobald der erste wieder frei ist.
- **Produkte mit Daten am Handy ausprobieren:** Auch ein Haushaltsbuch holst du jetzt mit „Code fürs Handy zeigen“ vor dem Veröffentlichen aufs Handy. Der Code schaltet genau ein Gerät frei. Du beginnst leer oder mit einer Kopie deiner Einträge, die echten bleiben unberührt. Produkte mit Anmeldung probierst du mit einem Konto aus, das nur dafür da ist.
- **Sicherung, auf die Verlass ist:** Ist dein erstes Produkt fertig, fragt DEVwerft einmal, ob es auf ein anderes Laufwerk sichern soll. Auf Wunsch schützt ein Passwort die Sicherung, dann sind auch die Einträge aus Produkten mit Datenbank dabei. Vorhandene Sicherungen werden mitverschlüsselt und bleiben lesbar. Schreib das Passwort auf, niemand kann es ersetzen. Einmal im Monat spielt DEVwerft jede Sicherung zur Probe zurück und ersetzt sie, wenn sie beschädigt ist.
- **Was einmal ging, geht weiter:** Hat eine Funktion in „Mein Produkt“ im Browser geklappt, bleiben ihre Schritte als Test in deinem Projekt und laufen nach jeder Änderung wieder mit. Macht ein Wunsch etwas Altes kaputt, fällt das auf und wird repariert. Nur ein Wunsch zu genau dieser Funktion ändert ihren Test, und das steht dann unter „Was bisher geschah“.
- **Stände benennen und merken:** Gib einem Stand deines Produkts einen Namen wie „Vor dem Sommerfest“ oder merk ihn dir mit einem Stern. Gemerkte stehen oben und bleiben erhalten, samt den Einträgen von damals. Kleine Bilder der Startseite helfen beim Wiederfinden, und was du veröffentlicht hast, ist von selbst gekennzeichnet.
- **Ideen für den Anfang:** Unter dem leeren Feld in „Mein Produkt“ stehen zwölf Beispielideen aus Familie, Verein und kleinem Betrieb. Ein Klick füllt das Feld, danach änderst du den Text, wie du willst.
- **Zugangsschlüssel für dein Produkt:** Braucht dein Produkt für Karten oder Übersetzungen einen Schlüssel, sagt dir eine Karte, wo du ihn bekommst und ob er etwas kostet. Er liegt im Schlüsselbund deines Rechners und erreicht nur das laufende Produkt, auch beim Ausprobieren am Handy, nie den Agenten. Könnte ihn jeder Besucher lesen, warnt DEVwerft dich vorher.
- **Verratene Schlüssel austauschen:** Stand ein Schlüssel oder Passwort jemals im Code, findet DEVwerft ihn jetzt auch in alten Ständen. Es führt dich Schritt für Schritt zum neuen Schlüssel, für elf häufige Anbieter mit passender Seite. Erledigt ist der Fund erst, wenn du bestätigst, dass der alte gesperrt ist. Auch Spiegel prüfen vor dem ersten Übertragen den ganzen Verlauf.
- **Pins machen nach einer Nutzungsgrenze von selbst weiter:** Erreicht dein Agent seine Nutzungsgrenze, machen die Pins Pause und zeigen, wann es weitergeht. Danach arbeitet jeder dort weiter, wo er war, einmal, nur im Budget und auch nach einem Neustart von DEVwerft. Mit „Doch nicht“ sagst du es ab, unter „Agent und Berechtigungen“ schaltest du es aus.
- **Dein Produkt erinnert von selbst:** In neuen Produkten mit Anmeldung stellst du an einem Eintrag Tag und Uhrzeit ein, dann bekommen alle in der Gruppe eine Nachricht. Auf deinem Server kommt sie auf Wunsch auch per E-Mail über dein eigenes Postfach, mit Bestätigung, Link zum Abbestellen und Obergrenze am Tag. Aus der Vorschau verschickt der Baustein nie eine E-Mail.
- **Rechte in Gruppen, Konten sperren:** Die Trainerin trägt ein, die Eltern lesen mit: In neuen Produkten mit Anmeldung darf jedes Mitglied einer Gruppe verwalten, eintragen oder nur lesen. Wer die App betreibt, sperrt Konten, und die sind sofort auf allen Geräten abgemeldet. Wer sein Konto löscht, nimmt auf Wunsch auch mit, was er in Gruppen eingetragen hat. Vor dem Veröffentlichen probiert DEVwerft aus, dass niemand mehr darf, als er soll. Schon gebaute Produkte laufen unverändert weiter.
- **Speicherplatz im Blick:** Unter „Sicherung“ siehst du, wie viel DEVwerft auf deiner Festplatte belegt und wofür, und löschst mit einem Klick, was du nicht mehr brauchst. Alte Pakete in ruhenden Arbeitskopien verschwinden von selbst und werden bei Bedarf neu geladen. Ungesicherte Arbeit, laufende Kopien und gemerkte Stände bleiben. Wird der Platz knapp, warnt DEVwerft dich, bevor du etwas bauen lässt.
- **Deine letzte Woche:** Ab Montag steht unter „Wartet auf dich“, was in der Woche davor in allen Projekten lief und was es gekostet hat. Jede Zahl führt dorthin, wo sie herkommt. War es ruhig, ist es ein Satz. Der Überblick entsteht ohne Agent, meldet sich nicht von selbst und lässt sich abschalten. Der Verbrauch unter „Modelle“ zeigt jetzt auch „Letzte Woche“.
- **Produkt als Vorlage:** Aus der Liste für den Sportverein wird eine für den Chor. Mit „Produkt kopieren“ bekommt ein fertiges Produkt einen Zwilling mit eigenem Namen, Ordner und Verlauf, und du sagst gleich dazu, was dort anders sein soll. Einträge, Zugangsschlüssel und die Veröffentlichung bleiben beim Original.
- **Ungewollte Änderungen am Aussehen:** Sieht die Startseite deines Produkts nach einer Änderung deutlich anders aus, am Computer oder auf dem Handy, zeigt dir „Mein Produkt“ beide Bilder nebeneinander. Eine andere Uhrzeit zählt nicht. Liegen plötzlich Texte übereinander, repariert der Agent das von selbst.
- **Ladezeit und Größe:** „Mein Produkt“ zeigt, wie viel deine Startseite am Handy lädt und wie lange das bei langsamem Netz dauert. Wird sie durch eine Änderung viel größer, meist durch ein zu großes Bild, verkleinert DEVwerft es, und dein Agent setzt es ein.
- **Heute Nacht bauen:** Neben „Genau so bauen“ merkst du den Bau jetzt für eine Uhrzeit vor, dann stört er weder dich noch dein Kontingent. Der Rechner bleibt bis dahin am Netzteil wach. Schlief er trotzdem, fragt DEVwerft dich am Morgen, statt mitten am Tag loszulegen. Je Produkt legst du auf Wunsch auch feste Zeiten fest, in denen von selbst gearbeitet wird.
- **Nach dem Veröffentlichen sieht DEVwerft nach:** Es öffnet deine Seite an der echten Adresse und probiert die wichtigste Funktion aus, ohne dort Einträge zu hinterlassen. Klappt es zweimal nicht, kommt die vorige Fassung zurück, und du liest in einem Satz, woran es lag. Eine kurze Störung im Netz löst das nicht aus.
- **Einfaches macht ein kleineres Modell:** Mit Claude Code oder Codex kannst du in „Mein Produkt“ jetzt „Ausgewogen“ wählen. Einfache Schritte baut dann ein kleineres Modell. Planen, Durchsehen und alles rund um Anmeldung und Sicherheit bleibt beim gewohnten, und es übernimmt, sobald etwas nicht klappt. Voreingestellt bleibt „Gründlich“, denn wie viel es spart, ist noch nicht gemessen. Unter „Wofür bisher“ siehst du, welcher Teil der Arbeit wie viel gebraucht hat.
- **Läuft alles? Ein Blick aufs Handy:** Die Begleiter-App zeigt, ob deine veröffentlichten Produkte laufen und wann zuletzt nachgesehen wurde. Hat ein Pin eine Frage, steht sie sofort oben. Du antwortest, hältst an oder lässt weitermachen, sobald du es am Rechner freigibst. Vom Handy aus arbeiten Pins immer vorsichtig.
- **Dein Produkt altert nicht mehr:** Erscheint ein Baustein in einer grundlegend neuen Fassung, schlägt „Mein Produkt“ den Umbau vor, höchstens einmal im Monat, mit Grund, Dauer und Kosten. Umgebaut wird in einer Kopie, und übernommen nur, wenn dort noch jede Funktion klappt, die vorher ging. „Später“ gilt drei Monate, außer es wird eine neue Sicherheitslücke bekannt.
- **DEVwerft merkt sich deine Vorlieben:** Hast du dir in zwei Produkten dasselbe gewünscht, etwa große Schrift oder keine Anmeldung, fragt DEVwerft, ob es sich das merken soll. Danach gilt es für jedes neue Produkt, und du schaltest es für einzelne wieder ab. Gemerkt wird nur, was du bejahst oder selbst einträgst. Namen, Adressen und Schlüssel schlägt DEVwerft nie vor, und die Liste bleibt auf deinem Rechner.
- **Erst zeigen, dann veröffentlichen:** Eine neue Fassung bekommt auf Wunsch einen eigenen Link für Familie oder Freunde, während alle anderen weiter die bisherige sehen. „So übernehmen“ veröffentlicht genau das Gezeigte, „Verwerfen“ löscht es wieder aus dem Internet. Wer den Link hat, kann hineinsehen, das sagt dir DEVwerft vorher.
- **Fotos und Dateien in deinem Produkt:** Ein Foto zur Pflanze, ein Beleg zur Ausgabe: In neuen Produkten mit Datenbank oder Anmeldung hängst du Fotos, PDF und Office-Dateien an Einträge. Fotos werden verkleinert und verlieren ihren Aufnahmeort. Sehen kann sie nur, wer auch den Eintrag sieht, und das probiert DEVwerft vor dem Veröffentlichen aus. Holst du die Einträge eines früheren Stands zurück, kommen ihre Dateien mit, ebenso in der Sicherung mit Passwort.
- **Rückmeldungen aus deinem Produkt:** Neue Produkte mit Anmeldung haben einen Knopf „Etwas stimmt nicht“. Was andere dort schreiben, holt DEVwerft von deinem Server ab, fasst Gleiches zusammen und zeigt es dir in „Mein Produkt“. Erst wenn du „Als Wunsch übernehmen“ klickst, bekommt es dein Agent. Versteckte Anweisungen in einer Meldung werden vorher entfernt. Wer meldet, liest vorher, wer den Text bekommt, und sein Konto steht nicht dabei.
- **Fehler im Betrieb repariert der Agent:** Ist dein Produkt gestört, sagt dir DEVwerft jetzt, ob es an der Adresse, am Anbieter oder an fehlenden Dateien liegt. Stürzt das Programm selbst ab, stellt der Agent den Fehler mit einem Test nach, behebt ihn und prüft alles. Dann steht da „Die Korrektur liegt bereit“, mit einem Knopf. Auf Wunsch beginnt er damit ohne Nachfrage, höchstens zweimal je Fehler und im Rahmen deines Budgets. Online geht nichts ohne deinen Klick.

### Verbessert

- **Bessere Rückfragen:** Ist deine Idee klar, soll dein Agent in „Mein Produkt“ gleich ohne Fragen auskommen. Ist sie vage, darf er bis zu fünf stellen, jede mit einer Empfehlung. Mit einem Klick überspringst du alle. Beschreibst du etwas neu, gehen schon gegebene Antworten nicht mehr verloren.
- **Aufgeräumte Seitenleiste:** Alle Werkzeuge stehen jetzt in 14 statt 25 Einträgen. Verwandtes liegt zusammen und wechselt über Reiter: „Code“ enthält Dateien, Prüfen, Git und Terminal, „Agenten“ enthält Modelle, Skills, MCP-Server und Gelernt. Ein Eintrag merkt sich, wo du zuletzt warst. Die Befehlspalette führt weiter direkt in jeden Bereich, und Fehlermeldungen in der ganzen App verlinken den Bereich, den sie nennen.
- **Eingabefelder bleiben im Bild:** Wer mit der Tastatur zu einem Feld unter dem Fensterrand geht, sieht es jetzt ganz. Mit manchen Schriften blieb es verdeckt.

### Behoben

- **Sicherheitslücken in Bausteinen sind viel schneller zu:** „Mein Produkt“ hebt betroffene Pakete jetzt selbst an und prüft danach alles. Bisher suchte der Agent dafür teils fast eine halbe Stunde, weil npm bei manchen Versionssprüngen mit einem eigenen Fehler abbrach („edgesOut“). DEVwerft umgeht ihn, auch bei der täglichen Pflege und beim Umstellen auf neue Hauptversionen.
- **„Platz freigeben“ lässt Versioniertes stehen:** Lag in einem ausgeschlossenen Ordner wie „node_modules“ eine Datei, die trotzdem in Git steht, löschte DEVwerft sie in der Arbeitskopie mit. Das passiert nicht mehr.
- **Pins prüfen ihre Arbeit immer selbst:** Brach die Selbstprüfung eines Pins ab, etwa an einer Nutzungsgrenze, übersprang er sie beim Fortsetzen. Jetzt holt er sie nach.

## [0.1.4] – 28.12.2026

DEVwerft übernimmt mehr und sagt vorher, was es kostet: Eine Leitung verteilt Arbeit an bis zu zehn Agenten zugleich. „Mein Produkt“ nennt vor dem Bauen Dauer und Kosten und sucht einen anderen Weg, wenn ein Schritt hängt. Fertige Produkte holst du per Code aufs Handy und benutzt sie gemeinsam mit Menschen, die du einlädst.

*DEVwerft takes on more and tells you the cost up front: a lead hands out work to up to ten agents at once. “My product” estimates time and cost before building and looks for another way when a step gets stuck. Open finished products on your phone with a code, and share them with people you invite.*

### Neue Funktionen

- **Wenn ein Schritt hängt:** „Mein Produkt“ versucht es nicht mehr dreimal gleich. Es sucht erst die Ursache und zerlegt den Schritt dann in kleinere. Erst danach fragt es dich, mit zwei Vorschlägen, von denen du nur einen auswählst, statt mit einem leeren Feld. Hast du mehrere Agenten, lässt du mit einem Klick einen anderen übernehmen oder erlaubst es von vornherein.
- **Dauer und Kosten vor dem Bauen:** „Mein Produkt“ sagt dir vorher, wie lange der Bau etwa dauert und was er kosten kann, immer als Spanne. Die Schätzung lernt aus Treffern und Fehlern deiner früheren Produkte, und während des Baus siehst du, womit am Ende zu rechnen ist. Mit einem Abo oder eigenen Modell siehst du die Zeit statt Dollar. Auf Wunsch hält der Bau an deiner Grenze an und fragt dich. Am Ende stehen Schätzung und tatsächlicher Aufwand nebeneinander.
- **Projektleitung mit Pins:** Unter „Projektleitung“ schreibst du, was entstehen soll. Die Leitung verteilt die Arbeit an bis zu zehn Pins zugleich. Jeder arbeitet in seiner eigenen Kopie, wird geprüft, bessert nach und wird übernommen. Zwei Pins bearbeiten nie dieselbe Datei, darüber wacht DEVwerft selbst. Du legst fest, was sie dürfen, und erlaubst auf Wunsch alles mit einem Klick. Das geht mit jedem unterstützten Agenten.
- **Dein Produkt am eigenen Handy:** „Code fürs Handy zeigen“ öffnet dein Produkt für 30 Minuten im Heimnetz. Du scannst den Code und probierst es sofort aus. Veröffentlichte Produkte haben jetzt Name und Symbol und lassen sich wie eine App auf den Startbildschirm legen. Mit eigener Datenbank geht das Ansehen im Heimnetz noch nicht.
- **Produkte gemeinsam benutzen:** Eine Einkaufsliste für die Familie, die alle sehen und sonst niemand: Neue Produkte mit Anmeldung haben jetzt Gruppen. Du lädst andere mit einem Link ein, Privates bleibt daneben privat. Neue Konten gibt es nur mit Einladung. Hat jemand sein Passwort vergessen, gibst du einen Link für ein neues weiter, ganz ohne E-Mail. Vor dem Veröffentlichen probiert DEVwerft mit drei Testkonten aus, dass nur die Gruppe ihre Einträge sieht.

### Behoben

- **Gemini baut lauffähige Produkte:** Gemini CLI durfte im Hintergrund keine Baudateien wie `package.json` anlegen, das Produkt ließ sich dann weder starten noch testen. DEVwerft erlaubt das jetzt für Dateien in deinem Projekt.
- **Kein Weiterbauen ohne Tests:** Findet DEVwerft in „Mein Produkt“ keinen Testlauf, fordert es ihn sofort nach. Bleibt er aus, hält der Bau an, statt ungeprüft weiter Zeit und Geld zu verbrauchen.
- **Pins bleiben nicht mehr aneinander hängen:** Änderte ein Pin eine Datei, die ein anderer gerade fertig gestellt hatte, konnte er mit „Dateien anderer Pins“ hängen bleiben. Jetzt bekommt er zuerst den fertigen Stand und baut darauf auf. Auch nach einem Absturz mitten in der Arbeit geht es zuverlässig weiter: Sperrdateien, die Git liegen ließ, halten Pins nicht mehr auf.
- **DEVwerft mitten in der Arbeit beendet:** Endete DEVwerft samt allen Agenten, etwa über den Task-Manager, galt ihre Arbeit nach dem Neustart manchmal als gescheitert. Jetzt gilt sie als unterbrochen und geht mit „Alle fortsetzen“ weiter.
- **Git-Einstellungen im falschen Augenblick gelesen:** Arbeiteten viele Agenten zugleich, konnte einer mit „could not read“ hängen bleiben, weil DEVwerft die Einstellungen gerade änderte. Das ist behoben.
- **Mehrere Arbeitskopien auf einmal:** Wurden zwei Kopien im selben Augenblick angelegt, konnte eine davon scheitern.
- **Schutz der Git-Einstellungen:** Legte DEVwerft eine Arbeitskopie an oder entfernte sie, konnte ein gerade laufender Agent danach die Git-Einstellungen des Projekts ändern. Das ist jetzt ausgeschlossen.
- **Eigene neue Datei im Weg:** Liegt im Projektordner eine neue Datei, die auch die Arbeit eines Agenten mitbringt, bietet DEVwerft jetzt an, sie zu sichern. Bisher kam nur eine Fehlermeldung.
- **Speichern unter Windows:** Las gerade jemand eine Datei von DEVwerft, konnte das Speichern mit „Access is denied“ scheitern. DEVwerft wartet jetzt den Augenblick ab.
- **Probelauf klickt genauer:** Lud eine Seite noch etwas nach, konnte der Probelauf danebenklicken und eine funktionierende Funktion als kaputt melden. Er klickt jetzt erst, wenn nichts mehr verrutscht.

### Noch nicht von Hand getestet

Automatische Tests laufen unter Linux, Windows und macOS. Die wichtigsten Wege spielen sie unter Linux und Windows in der fertigen App durch, unter macOS wird die App nur installiert und geöffnet. Fast alles davon lief mit nachgebauten Agenten und Modellen. Mit einem echten Modell (Gemini) hat der Ablauf hinter „Mein Produkt“ ein Produkt mit fünf Funktionen ganz fertig gebaut, allerdings außerhalb der App-Oberfläche. Noch nie ausprobiert haben wir:

- **Projektleitung mit Pins** mit echten Modellen.
- **Wenn ein Schritt hängt:** ob das Zerlegen und ein anderer Agent bei echten Modellen wirklich weiterhelfen.
- **Dauer und Kosten** bei größeren Produkten und bei Produkten mit Anmeldung.
- **Dein Produkt am Handy** mit einem echten Telefon.
- **Produkte gemeinsam benutzen** auf einem Server mit eigener Adresse.
- **Was schon bei 0.1.3 offen war:** Anmelden per Klick, Rückfragen und Nutzungsgrenzen mit echten Konten, Kommentare in Pull Requests, die Begleiter-App auf einem echten Telefon, Diktieren mit echtem Mikrofon, große Modelle auf echter Grafikkarte, voller Schutz auf einem normalen Windows-Rechner und das Update über den Knopf unter macOS.

Fällt dir etwas auf, [melde es uns](https://github.com/dalu951/devwerft/issues/new/choose).

*Automated tests run on Linux, Windows and macOS. They play through the main paths in the finished app on Linux and Windows; on macOS the app is only installed and opened. Nearly all of this used simulated agents and models. With a real model (Gemini), the process behind “My product” completed one product with five features, though outside the app’s interface. Not yet tried: the project lead and stuck steps with real models, estimates for larger products and products with sign-in, your product on a real phone, shared products on a server with its own address, and everything listed as untested for 0.1.3.*

## [0.1.3] – 25.12.2026

Vom leeren Rechner zum eigenen Produkt: DEVwerft installiert, was fehlt, und zeigt an jedem Halt, wie es weitergeht. Du steuerst Agenten während der Arbeit, gehst zurück, änderst per Klick und diktierst. „Mein Produkt“ probiert Fertiges selbst im Browser aus. Am Handy liest und schreibst du mit, und unter Windows öffnen sich keine schwarzen Fenster mehr. Version 0.1.2 ist nie erschienen, ihr Inhalt steckt hier mit drin.

*From an empty computer to your own product: DEVwerft installs what is missing and shows you the way on whenever it stops. Steer agents while they work, go back, change things with a click, and dictate. “My product” tries out finished work in a real browser. Read and write along on your phone, and no more black windows on Windows. Version 0.1.2 was never released; its changes are included here.*

### Neue Funktionen

- **Vom leeren Rechner zur ersten Idee:** Fehlen Git, Node.js oder ein Agent, zeigt DEVwerft „Was noch fehlt“ und installiert es auf Klick, ohne Administratorrechte, ohne Terminal und ohne Neustart. Vorher steht dabei, welches Konto Claude Code und Codex brauchen und wie es ohne Konto mit einem eigenen Modell geht. Auch anmelden kannst du dich per Klick.
- **Immer ein Knopf, der weiterhilft:** Wartet „Mein Produkt“ auf dich, löst du es gleich dort: Budget erhöhen, neu anmelden, Neues freigeben oder Zugangsdaten nur auf deinem Rechner behalten. Nennt ein Hinweis einen Bereich, den die einfache Ansicht ausblendet, führt ein Klick auf den Namen dorthin.
- **Parallele Agenten sofort startklar:** Je Projekt stellst du einmal ein, was vor dem Start läuft (etwa `npm ci`) und welche Dateien wie `.env` mitkommen. Jeder Agent bekommt einen eigenen Port, damit mehrere dieselbe Web-App gleichzeitig starten können. Mitgenommene Dateien kommen nicht in Commits: Hat ein Agent sie doch gesichert, hält DEVwerft das Übernehmen an. Du wählst den Ausgangs-Branch und den Ort und siehst den belegten Speicherplatz. Neu ist auch: „Branch behalten“ sichert offene Änderungen vorher, und übernommen wird nur, wenn das Projekt auf dem Ausgangs-Branch steht.
- **Am Handy weiterschreiben:** In der Begleiter-App liest du ganze Unterhaltungen, auch frühere, und schreibst dem Agenten weiter. Arbeitet er noch, wartet deine Nachricht. Vom Handy aus arbeitet er immer vorsichtig und fragt nach. Beides schaltest du am Rechner unter „Handy“ frei. Dort gestartete Sitzungen stehen jetzt im Verlauf und gehen am Rechner weiter.
- **„Mein Produkt“ am Handy:** Unterwegs siehst du, wie weit dein Produkt ist, samt Bildern vom Ausprobieren. Du bestätigst, was entstehen soll, beantwortest Fragen und schickst Wünsche. Beides schaltest du am Rechner unter „Handy“ frei.
- **Änderungen am Handy ansehen:** Unterwegs liest du, was ein Agent im Code geändert hat, und siehst offene Pull Requests und den Stand der CI, bei Rot mit dem Protokoll. Zugangsdaten werden ausgeblendet. Auch das schaltest du am Rechner erst frei.
- **Eigene Automationen:** Schreib in eigenen Worten auf, was ein Agent regelmäßig tun soll, nach Zeitplan oder bei einem neuen Issue, Kommentar oder CI-Lauf. Jede Automation hat Budget, Freiheitsstufe und einen Probelauf. Ergebnisse stehen unter „Wartet auf dich“. Nach dem Ruhezustand wird höchstens ein Lauf nachgeholt, und nichts startet doppelt.
- **Weitermachen statt neu anfangen:** Erreicht dein Agent seine Nutzungsgrenze, zeigt DEVwerft, wann es weitergeht, und macht auf Wunsch zur passenden Zeit von selbst weiter, einmal und nur im Budget. „Feature bauen“ merkt sich jeden fertigen Schritt: Nach einer Grenze, einem Fehler oder dem Beenden der App geht es dort weiter, ohne Fertiges zu wiederholen. „Mein Produkt“ setzt eine angefangene Aufgabe ebenso fort. Auch parallele Agenten behalten ihren Verlauf nach einem Neustart.
- **Pausen am Handy:** Hält eine Nutzungsgrenze deinen Agenten an, siehst du am Handy, wann er von selbst weitermacht, und setzt die Arbeit mit „Jetzt weiter“ sofort fort. Wartet „Mein Produkt“ auf dich, steht das dort gleich, ohne dass du den Reiter wechselst.
- **Git-Einblick:** „Git“ zeigt den ganzen Verlauf mit allen Zweigen und bleibt auch bei zehntausenden Commits flüssig. Unter „Dateien“ siehst du neben jeder Zeile, wer sie wann geändert hat, und zu jeder Datei alle Änderungen, auch unter früheren Namen.
- **Alle Agenten fragen nach:** In der freien Sitzung holen sich mit „Rückfragen an mich“ jetzt auch Codex, Kimi Code, OpenCode, Qwen Code und Gemini CLI dein Okay und stellen Fragen, am Rechner und am Handy. Gemini CLI und OpenCode 1 bitten nur um Freigaben. Klappt das Nachfragen nicht, arbeitet der Agent wie bisher weiter und sagt es dir. Kimi Code kennt jetzt alle drei Freiheitsstufen und baut ab Version 2.11 auch „Mein Produkt“ und Features.
- **Antigravity CLI:** DEVwerft steuert jetzt auch Googles Nachfolger von Gemini CLI, mit allen Freiheitsstufen und Rückfragen, am Rechner und am Handy.
- **Gemini CLI mit privatem Google-Konto:** Google hat das abgeschaltet. Statt eines Anmeldefehlers zeigt DEVwerft jetzt unter „Einrichtung“ zwei Wege, wie es weitergeht: mit Antigravity CLI oder mit einem API-Schlüssel.
- **Restkontingent bei Codex:** Unter der Agentenauswahl siehst du nach dem ersten Auftrag mit Rückfragen, wie viel von deinem Kontingent übrig ist und wann es neu zählt.
- **Seit wann gibt es den Fehler?** Du nennst einen Befehl, der den Fehler zeigt. DEVwerft prüft frühere Stände und findet den Commit, der ihn gebracht hat, dein Agent erklärt ihn auf Wunsch. Die alten Stände laufen in einem eigenen Ordner, dein Projekt und ungesicherte Änderungen bleiben unberührt.
- **Pflege auch für Python, PHP, Ruby und Yarn:** „Sicher aktualisieren“ und der Autopilot heben jetzt auch Pakete aus uv, Poetry, `requirements.txt`, Composer, Bundler und Yarn an. Die Wartefrist gilt dort genauso, und Sicherheitskorrekturen kommen sofort. Die Paketwerkzeuge laufen abgeschottet an einer Kopie. Fehlt eines, kommen die anderen Teile des Projekts trotzdem dran.
- **Autopilot auf dem neuesten Stand:** Vor jeder Prüfung holt er die neuesten Commits vom Git-Dienst, dein Ordner bleibt dabei unberührt. Neu sagt er dir auch, wenn `AGENTS.md` Befehle oder Pfade nennt, die es nicht mehr gibt.
- **Testen die Tests wirklich etwas?** DEVwerft merkt selbst, wenn ein Agent Tests löscht oder überspringt oder wenn kein einziger Test lief, und fragt ihn danach. Auf Wunsch baut es kleine Fehler in eine Kopie deines Projekts ein und zeigt, welche kein Test bemerkt und welche geänderten Zeilen kein Test ausführt. Dein Agent bessert die Tests dann nach. In dein Projekt kommen die Fehler nie.
- **Große Versionssprünge geführt umstellen:** Unter „Repo-Pflege“ → „Abhängigkeiten“ steht bei neuen Hauptversionen jetzt „Umstellen …“. Dein Agent liest die Umstiegsanleitung, ändert den Code in kleinen Schritten und sucht nach Resten der alten Version. DEVwerft prüft vorher und nachher, und alles geschieht in einer eigenen Kopie. Am Ende schlägst du auf Klick einen Pull Request vor oder erfährst, woran es lag. Das geht mit Rust, JavaScript und Python.
- **Dein Konto bleibt sicher:** Manche Abos erlauben nur Arbeit, bei der jemand dabei ist, zum Beispiel das von Kimi. DEVwerft erkennt jetzt je Agent, ob ein Abo oder ein API-Schlüssel dahintersteht, und startet damit nichts ohne dich, was der Anbieter verbietet. Unter „Modelle“ siehst du Konto, Regel und Quelle und wählst auf Wunsch ein anderes Modell für Läufe ohne Aufsicht. Mit API-Schlüssel arbeitet Kimi Code nach einer Nutzungsgrenze jetzt auch von selbst weiter.
- **Voller Schutz unter Windows:** Ein Klick unter „Einrichtung“, und Agenten sehen auch unter Windows nur noch dein Projekt und ihre Werkzeuge. Installationsskripte von Paketen laufen im selben Schutz. Windows fragt dafür einmal nach Administratorrechten.
- **Internet nur für erlaubte Ziele:** Auf Wunsch erreichen Agenten eines Projekts nur ihr Modell, die üblichen Paketverzeichnisse und was du erlaubst. Gesperrte Ziele siehst du und erlaubst sie mit einem Klick.
- **Große Pull Requests ganz geprüft:** Bisher las dein Agent nur den Anfang. Jetzt prüft er in Teilen und führt sie zusammen. Vorher siehst du, was das ungefähr kostet, danach, welche Dateien geprüft sind und welche nicht. Auf Wunsch gibt ein zweiter Agent unabhängig seine Meinung ab, und du siehst, wo sich beide widersprechen. Laufende Prüfungen lassen sich anhalten.
- **Echtheit prüfen:** Neben jeder Version liegen ab jetzt Prüfsummen, eine Stückliste und ein Herkunftsnachweis. Damit prüfst du, ob dein Download wirklich aus dem Quellcode von DEVwerft stammt.
- **Stückliste für deine Software:** Unter „Repo-Pflege“ im Reiter „Sicherheit“ und in „Mein Produkt“ speicherst du eine Datei mit allen fremden Bausteinen und ihren Versionen, zum Beispiel für einen Kunden. Was sich nicht erfassen ließ, steht dabei.
- **Kommentare in Pull Requests abarbeiten:** Unter „Reviews“ siehst du, was andere zu deinen Pull Requests angemerkt haben, bei allen Git-Diensten. Du wählst Anmerkungen aus, dein Agent bessert in einer eigenen Kopie nach und entwirft Antworten. Du liest alles, änderst es und gibst es frei. Vorher wird nichts gesendet. Antworten und als erledigt markieren kannst du auch selbst.
- **Befunde an der richtigen Zeile:** Schickst du eine Prüfung ab, stehen die Befunde jetzt auch bei GitLab, Gitea, Bitbucket und Azure DevOps direkt an der Zeile, bisher nur bei GitHub.
- **CI neu starten:** Fehlgeschlagene Läufe startest du mit einem Knopf neu, ohne die Seite deines Git-Dienstes zu öffnen.
- **Begleiter-App ohne Rechner ausprobieren:** „Ohne Rechner ausprobieren“ zeigt am Handy alle Funktionen mit erfundenen Beispielen. Gesendet wird dabei nichts.
- **Du entscheidest, was an eine KI geht:** Bevor deine erste Nachricht vom Handy bei einem KI-Anbieter landet, nennt die App die möglichen Anbieter und fragt dich. Unter „Datenschutz und KI“ nimmst du die Zustimmung zurück, liest die Datenschutzerklärung und meldest unangemessene KI-Antworten.
- **Einfach erklären:** Neben jeder Auswahlfrage deines Agenten steht jetzt ein ? im Kreis, in „Mein Produkt“, in Sitzungen, unter „Wartet auf dich“ und am Handy. Dein Agent erklärt dir ausführlich und ohne Fachwörter, worum es geht, was jede Möglichkeit bedeutet und wonach du dich richten kannst. Entscheiden tust weiter du.
- **Ändern per Klick:** In „Mein Produkt“ klickst du auf die Stelle, die anders werden soll, heftest Wünsche an und schickst sie zusammen ab. Dein Agent ändert nur diese Stellen. Texte, Farben, Ecken und Schrift änderst du sofort selbst, ohne Agent und ohne Kosten.
- **Nachsteuern, während der Agent arbeitet:** In der freien Sitzung schreibst du weiter, während der Agent arbeitet. Nachrichten reihen sich ein, lassen sich umordnen und zurückholen und gehen danach von selbst los. Claude Code hört mit „Sofort sagen“ schon beim nächsten Arbeitsschritt zu. Bricht ein Lauf ab, geht nichts verloren.
- **Zurück in jeder Sitzung:** Vor jedem Auftrag in der freien Sitzung hält DEVwerft deine Dateien fest, auch die ungesicherten. Mit „Hierher zurück“ holst du jeden Zwischenstand genau wieder oder beginnst dort eine neue Sitzung, die nur kennt, was davor war. Vorher siehst du, welche Dateien sich ändern, und auch das Zurücksetzen lässt sich rückgängig machen.
- **Im Browser ausprobiert:** Bevor „Mein Produkt“ fertig meldet, öffnet DEVwerft das Ergebnis in einem echten Browser, benutzt jede Funktion einmal und zeigt dir Bilder von vorher und nachher. Leere Seiten gelten nicht mehr als fertig.
- **Für alle bedienbar:** „Mein Produkt“ misst im Browser, ob Schrift gut lesbar ist (hell und dunkel), ob alles auch ohne Maus geht und ob Knöpfe, Felder und Bilder Namen haben. Funde behebt der Agent in einem kleinen, eigenen Schritt. Geht dabei eine Funktion kaputt, wird der Versuch verworfen. Du siehst, was offen bleibt und was nur Menschen prüfen können.
- **Bilder und Dateien anhängen:** In Sitzungen, „Feature bauen“ und „Mein Produkt“ fügst du Bildschirmfotos ein, ziehst Dateien hinein oder wählst sie aus. Jeder Agent bekommt sie so, wie er sie versteht. Kann ein Modell keine Bilder sehen, sagt DEVwerft das vor dem Start. Ins Projekt kommt davon nichts von selbst.
- **KI-Antwort melden:** Schreibt ein Agent etwas Anstößiges oder Gefährliches, führt ein Knopf unter „Einrichtung“ zum passenden Formular.
- **Geprüfte Agentenversionen:** Die Einrichtung zeigt zu jedem Agenten, ob DEVwerft mit deiner Version geprüft ist. Die neuesten Versionen werden täglich getestet, damit Brüche auffallen, bevor du sie bemerkst.
- **Wartet auf dich:** Fragen, Freigaben, rote CI, geprüfte Pull Requests und Ergebnisse aus allen Projekten stehen an einem Ort. Du antwortest direkt dort oder verschiebst es. DEVwerft meldet sich auf dem Rechner und auf Wunsch über ntfy auf dem Handy, dort ohne Projekt und Auftrag.
- **Verlauf durchsuchen:** Im neuen Bereich „Verlauf“ findest du jeden Satz aus früheren Sitzungen und Abläufen wieder, auch über alle Projekte. Unterhaltungen aus dem Terminal lassen sich übernehmen, und eine Sitzung kann mit einer prüfbaren Kurzfassung an einen anderen Agenten gehen. Entferntes landet jetzt im Papierkorb, auf Wunsch räumt DEVwerft Altes von selbst dorthin.
- **Produkte mit Datenbank und Anmeldung:** Zwei neue Vorlagen, „Web-App mit Daten“ und „Web-App mit Anmeldung“, laufen ohne Internet und ohne Konto bei einem Anbieter. „Mein Produkt“ wählt sie, wenn deine Idee sie braucht. DEVwerft startet das Produkt selbst und probiert mit zwei Testkonten aus, ob jeder nur seine eigenen Einträge sieht. Mit Anmeldung bekommst du ein fertiges Paket für deinen eigenen Server.
- **Läuft es noch?** DEVwerft sieht regelmäßig nach, ob dein veröffentlichtes Produkt erreichbar ist, ob das Zertifikat gilt und auf Wunsch, wann die Domain abläuft. Produkte mit Anmeldung zählen Fehler im Betrieb bei sich, ohne Eingaben oder Konten zu speichern. Stimmt etwas nicht, steht es mit Hilfe zur Reparatur unter „Wartet auf dich“ und verschwindet von selbst, wenn es behoben ist. Nachgesehen wird nur, solange DEVwerft läuft.
- **Modell auf deinem Rechner:** DEVwerft sieht nach, was dein Rechner schafft, empfiehlt ein passendes Modell und lädt, startet, prüft und verbindet es auf einen Klick. Reicht der Rechner nicht, rät die App ab und sagt warum.
- **Zurück mit allem, was dazugehört:** Gehst du bei „Mein Produkt“ zu einem früheren Stand, passen Code, Daten und Plan wieder zusammen. Du siehst vorher, welche Schritte wegfallen und welche Daten gelten. DEVwerft hebt vor jedem Schritt eine Kopie deiner Einträge auf und probiert Änderungen an der Datenbank zuerst an einer Kopie aus.
- **Aufträge diktieren:** Unter den Auftragsfeldern steht jetzt ein Mikrofonknopf. Du lädst einmal ein Sprachmodell, danach erkennt DEVwerft Deutsch und Englisch ohne Internet auf deinem Rechner. Der Text erscheint zum Bearbeiten und wird nie von selbst abgeschickt, die Aufnahme wird nicht gespeichert.

### Behoben

- **Keine rohen Fehlermeldungen mehr:** Fehlt Git oder klappt etwas mit Dateien oder Netz nicht, sagt DEVwerft in Worten, was los ist und wie es weitergeht, statt „os error 2“ zu zeigen.
- **Eine beschädigte Datei sperrt nichts mehr:** Wird nach einem Stromausfall oder bei voller Festplatte eine Datei von DEVwerft unlesbar, fängt nur dieser Bereich neu an. Der alte Inhalt liegt beiseite, und oben im Fenster steht, was betroffen ist. Standen dort dein Budget, deine Modelle oder der Schutz, startet kein Agent, bis du es bestätigst.
- **Links öffnen sich:** Links in der App, etwa zu Pull Requests, Anleitungen und Regeln der Anbieter, taten nichts. Jetzt gehen sie im Browser auf, auch aus dem AppImage unter neuen Linux-Fassungen. Klappt es einmal nicht, zeigt DEVwerft die Adresse.
- **Kein verlorener Eintrag beim ersten Speichern:** Legten zwei Vorgänge gleichzeitig dieselbe Datei von DEVwerft zum ersten Mal an, konnte ein Eintrag verschwinden. Jetzt wartet der zweite.
- **AppImage unter Linux:** Agenten, Terminal und Tests bekommen jetzt deine Umgebung statt der des AppImage. Bisher startete Python darin nicht, und auf Ubuntu 26.04 auch kein Agent aus npm. Nach einem Update startet DEVwerft dort wieder von selbst.
- **Updates ohne Datenverlust:** Jede neue Fassung öffnet vor dem Erscheinen die Daten älterer Fassungen, und die alte App muss sich selbst aktualisieren können.
- **Abgelehnt ist abgelehnt, auch unter Windows:** Lehntest du unter „Prüfen“ eine Änderung ab, blieb die Datei unter Windows oft als leerer Eintrag in der Liste und auch unter „Git“ als geändert stehen, weil Git andere Zeilenenden schreibt. Jetzt verschwindet sie.
- **Gleich lostippen, auch unter Windows:** Öffnest du unter „Prüfen“ einen Kommentar, benennst ein Projekt um oder suchst im Verlauf, steht der Cursor jetzt sofort im Feld. Bisher blieb er unter Windows auf dem Knopf.
- **Keine halb gelösten Konflikte im Projekt:** Hält ein Agent einen Konflikt für gelöst, obwohl noch Konfliktzeichen in den Dateien stehen, übernimmt DEVwerft nichts. Du siehst die Stellen und lässt den Agenten aufräumen oder sagst, dass es so gewollt ist. Das gilt auch unter „Git“ und bei allem, was Agenten ohne dich erledigen.
- **Kein Commit lässt Änderungen aus:** Wurde eine Datei sehr schnell zweimal geschrieben und blieb dabei gleich groß, konnte sie im Commit fehlen, etwa die Sperrdatei bei einem Versionssprung. Das ist behoben.
- **Kopplung bleibt auf dem Handy:** Android nimmt den Schlüssel der Kopplung nicht mehr in Sicherungen auf. Die App trägt jetzt auch das Symbol von DEVwerft.
- **Tests laufen auch in der Kopie:** Arbeitet dein Agent Kommentare in Pull Requests ab oder läuft eine Automation nach Zeitplan, installiert DEVwerft vorher die Pakete deines Projekts in der Arbeitskopie. Installationsskripte bleiben aus, und zu neue Pakete aus einem Pull Request werden nicht geholt. Läuft eine Prüfung trotzdem nicht, steht der Grund dabei.
- **Yarn ohne Installationsskripte:** In „Mein Produkt“, bei Versionssprüngen und in der Testprobe führte Yarn beim Installieren noch Skripte fremder Pakete aus, wenn auch nur abgeschottet. Das unterbleibt jetzt.
- **Englische Fehlermeldungen:** Stellst du die App auf Englisch, erscheinen jetzt auch Fehler und Hinweise aus dem Inneren der App auf Englisch, am Rechner und am Handy, auch im Verlauf. Bisher blieben sie deutsch.
- **Feste Versionen im Sicherheits-Scan:** Die erzeugte CI-Datei nennt jetzt genaue Versionen statt „die neueste“. So gelangt nichts Ungeprüftes in deine CI. Eine vorhandene Datei legst du dafür neu an.
- **Ohne Maus bedienbar:** Dialoge, Befehlspalette und Ersteinrichtung halten den Fokus fest, auch mit Umschalt+Tab unter Linux. Überall siehst du, wo du gerade stehst.
- **Besser lesbar:** Blasse Schrift hat jetzt hell wie dunkel genug Kontrast.
- **Bildschirmleser:** Die Befehlspalette meldet sich unter Linux jetzt beim Öffnen und nennt den gewählten Treffer.
- **Parallele Agenten unter macOS:** Startete DEVwerft gerade ein anderes Programm, galten freie Ports manchmal als belegt. Die Suche öffnet sie dafür nicht mehr selbst.
- **Prüfung vor dem Veröffentlichen:** Auf langsamen oder ausgelasteten Rechnern wartet sie jetzt länger auf die Anmeldung an deinem Produkt. Bisher meldete sie dann, dass sie an Tabellen nicht herankam.
- **Schutz unter macOS:** Ein Agent konnte den Git-Ordner deines Projekts umbenennen und so geschützte Einstellungen darin ändern. Das geht nicht mehr.
- **Sicherheitsprüfung ohne blinden Fleck:** Stand eine Sperrdatei in Git, ihr Ordner aber in `.gitignore`, las DEVwerft sie nicht und meldete trotzdem „Keine bekannten Probleme“. Jetzt wird alles gelesen, was in Git steht. Auch Suchen und Ersetzen, große Versionssprünge und die Freigabe neuer Projekte übersehen solche Dateien nicht mehr.
- **Agenten kommen sich nicht mehr in die Quere:** Bisher konnten „Mein Produkt“, „Feature bauen“ und eine freie Sitzung gleichzeitig im selben Ordner arbeiten, und halbe Dateien landeten in fremden Commits. Jetzt sagt DEVwerft, wer gerade arbeitet. Wünsche und Vorgemerktes beginnen von selbst, sobald Platz ist. Parallele Agenten arbeiten wie gewohnt nebenher.
- **„Mein Produkt“ nach einem unterbrochenen Feature:** Stand „Feature bauen“ noch an einer Nutzungsgrenze, baute „Mein Produkt“ auf dem halbfertigen Stand auf und kam nicht voran. Jetzt beginnt es auf deinem Hauptbranch, und das Feature lässt sich danach ohne Verlust fortsetzen.
- **Parallel arbeiten, während dein Produkt entsteht:** Was parallele Agenten und Automationen in dieser Zeit schafften, ließ sich hinterher nicht übernehmen. Jetzt gehen sie vom geprüften Stand deines Produkts aus. Auch Arbeit, die schon feststeckt, kannst du wieder übernehmen.
- **Nach einem Neustart geht nichts mehr unter:** Wird DEVwerft mitten in der Arbeit beendet, steht beim nächsten Start unter „Wartet auf dich“, was unterbrochen wurde, auch bei einer offenen Freigabe. Ein Klick bringt dich hin, und der Agent macht dort weiter.
- **Kein Branchwechsel mitten im Bau:** Unter „Git“ konntest du einem arbeitenden Agenten den Branch wegnehmen. Jetzt wartet DEVwerft damit und sagt dir, wer gerade arbeitet.
- **Arbeit paralleler Agenten geht nicht mehr unter:** Legte ein Agent einen eigenen Branch an, verschwand seine Arbeit aus „Parallel“. Jetzt bleibt sie dort und lässt sich übernehmen.
- **Konflikte zwischen parallelen Agenten:** „Lösung wählen“ öffnet jetzt wirklich die Auswahl. Lässt ein Agent einen Konflikt halb gelöst liegen, sagt DEVwerft, welche Dateien es betrifft. Fehlermeldungen bleiben stehen, und zwei Übernahmen kurz hintereinander stören sich nicht mehr.
- **Handy nach einer Funkpause:** Was am Rechner schon beantwortet ist, fragt dich das Handy nicht noch einmal, und ein Feature steht wieder beim richtigen Schritt. Beendest du DEVwerft, zeigt das Handy es sofort.
- **Claude Code mit eigenem Modell:** In „Selbstständig“ laufen Tests, Installationen und Commits jetzt, statt wegzufallen und den Lauf scheitern zu lassen. Das gilt unter Linux mit vollem Schutz. Wo er fehlt, sagt DEVwerft vor dem Start, dass nur Dateien bearbeitet werden.
- **Keine schwarzen Fenster unter Windows:** Agenten, Git und Prüfungen laufen unsichtbar im Hintergrund. Vorher konnte ein Konsolenfenster aufgehen, und wer es schloss, beendete den Agenten.
- **Windows:** Git-Hooks laufen, bei Projekten mit Git LFS entsteht kein Ordner `dev/null` mehr, ein gespeichertes Design wird wieder als eigener Stand gesichert, wiederhergestellte Dateien behalten ihre Zeilenenden, und die Vertrauensprüfung zeigt, was sich geändert hat.
- **Anhalten unter macOS:** beendet auch eine hängende Übertragung zum Git-Server.
- **Vertrauensprüfung:** zeigt auch bei Verweisen ins Leere, wohin sie führen.
- **Updates nicht mehr übersehen:** Der Hinweis auf eine neue Version bleibt unten in der Seitenleiste sichtbar. In kleinen Fenstern musste man bisher dorthin scrollen.
- **Codex unter Ubuntu ab 24.04:** kann in abgeschotteten Projekten wieder Dateien ändern und Befehle ausführen.
- **Qwen Code:** Scheitert ein Lauf, etwa an der Anmeldung, steht jetzt der Grund dabei.
- **Kleinere Modelle:** Sie hören, welche Werte die Design-Datei erlaubt, und wiederholen falsch geschriebene Werkzeugnamen, statt aufzugeben.

### Noch nicht von Hand getestet

Automatische Tests laufen unter Linux, Windows und macOS. Die wichtigsten Wege spielen sie unter Linux und Windows in der fertigen App durch, unter macOS wird die App nur installiert und geöffnet. Fast alles davon lief mit nachgebauten Agenten und Modellen. Noch nie ausprobiert haben wir:

- **Neue Funktionen mit echten Konten und Modellen:** Anmelden per Klick, Rückfragen von Codex, Kimi Code, OpenCode, Qwen Code, Gemini CLI und Antigravity CLI, Nutzungsgrenzen, „Einfach erklären“, große Versionssprünge, „Im Browser ausprobiert“ und „Ändern per Klick“.
- **Kommentare in Pull Requests** mit echten Konten bei den Git-Diensten.
- **Die Begleiter-App** auf einem echten Telefon.
- **Diktieren** mit echtem Mikrofon. Unter Linux lief es mit einem nachgebauten.
- **Modell auf deinem Rechner** mit echter Grafikkarte und den großen Modellen der Liste.
- **Voller Schutz unter Windows** auf einem normalen Rechner mit der Frage nach Administratorrechten.
- **Das Update unter macOS** über den Knopf in der App. Unter Linux und Windows ist es automatisch geprüft.

Fällt dir etwas auf, [melde es uns](https://github.com/dalu951/devwerft/issues/new/choose).

*Automated tests run on Linux, Windows and macOS. They play through the main paths in the finished app on Linux and Windows; on macOS the app is only installed and opened. Nearly all of this used simulated agents and models. Not yet tried: the new features with real accounts and models, pull request comments with real Git service accounts, the companion app on a real phone, dictation with a real microphone, local models on a real graphics card, full protection on an ordinary Windows computer, and updating from within the app on macOS.*

## [0.1.1] – 23.12.2026

Mehr Schutz, bevor etwas schiefgeht, und viele Korrekturen aus den ersten Durchläufen mit echten Modellen. Agenten starten jetzt auch unter Windows zuverlässig.

*More protection before something goes wrong, and many fixes from the first runs with real models. Agents now start reliably on Windows, too.*

### Neue Funktionen

- **Eigene Modelle prüfen:** DEVwerft stellt fest, wie viel Text ein eigenes Modell wirklich liest, ob es Werkzeuge richtig aufruft und wie schnell es ist, und nennt bei Problemen die passende Einstellung. Kontext und Zeitlimit bekommt danach jeder Agent passend zum Modell.
- **Fremdenblick vor dem Veröffentlichen:** DEVwerft sieht nach, ob Unbekannte oder andere angemeldete Nutzer an die Daten deines Produkts kommen, erklärt Funde in Alltagssprache und lässt sie auf Wunsch reparieren. Offenes geht nur mit deiner ausdrücklichen Bestätigung online
- **Alle Repositories, Pull Requests und Issues:** Unter „Dienste“ fehlt nichts mehr, auch nicht hinter den ersten 50 Einträgen. Pull Requests und Issues lassen sich durchsuchen. Begrenzt ein Dienst die Anfragen, sagt DEVwerft, ab wann es weitergeht.
- **Vertrauensprüfung für Projekte:** Bringt ein Projekt Dateien mit, die Agenten von selbst ausführen, oder ändert ein Pull sie, startet kein Agent, bis du sie gesehen und freigegeben hast. Vorhandene Projekte mit solchen Dateien fragen nach dem Update einmal nach.
- **Schutz vor versteckten Anweisungen:** Unsichtbares in Issues, Pull Requests und CI-Protokollen wird entfernt, bevor ein Agent sie liest, und dir angezeigt
- **Terminals nach dem Neustart:** was offen war, bietet DEVwerft wieder an, ohne etwas von selbst zu starten
- **Regeln deines Repositorys:** Commits laufen durch die Hooks des Projekts, werden bei Bedarf signiert und legen große Dateien in Git LFS ab, auch wenn ein Agent oder der Autopilot sie macht
- **Sicherheitsprüfung für alle gängigen Paketmanager:** liest auch pnpm, Yarn, Bun, uv, Poetry, Composer und Bundler und zeigt, was nicht geprüft werden konnte
- **Budget, das wirklich bremst:** Ist das Monatsbudget aufgebraucht, startet von selbst kein Agent mehr, und bei jedem Start von Hand fragt DEVwerft nach. Neu sind Grenzen in Tokens für Abos und eigene Modelle und Grenzen je Projekt. PR-Prüfungen, CI-Reparaturen, Forschung und Modellvergleiche zählen jetzt mit.
- **Fehlerbericht, der bei dir bleibt:** Nach einem Absturz zeigt DEVwerft beim nächsten Start einen bereinigten Bericht zum Lesen, Kopieren oder Melden. Von selbst wird nichts gesendet
- **Vorsicht bei neuen Paketen:** Aktualisierungen warten drei Tage, bis untergeschobene Versionen aufgefallen sind, Sicherheitskorrekturen kommen sofort. Fügt ein Agent ein erfundenes, ganz frisches oder als Schadsoftware gemeldetes Paket hinzu, hält DEVwerft an und sagt warum. Die Frist ist einstellbar.
- **Zeitlimit für Prüfungen:** Tests und Builds, die nicht enden, werden nach einer einstellbaren Zeit beendet und verständlich gemeldet

### Behoben

- **Bitbucket Cloud:** Die Liste der Repositories lädt wieder, nachdem Atlassian die alte Abfrage abgeschaltet hat. Das Token braucht dafür zusätzlich Leserecht für Workspaces.
- **Öffentliche Repositories:** Der Filter „Öffentlich“ unter „Dienste“ wirkt jetzt.
- **Agenten unter Windows:** Mit npm oder pnpm installierte Agenten werden erkannt und starten. Vorher galten sie als nicht installiert oder brachen mit „batch file arguments are invalid“ ab. Aufträge mit mehreren Zeilen und Sonderzeichen kommen unverändert an und können keine Windows-Befehle auslösen.
- **Anhalten:** beendet jetzt wirklich alles, auch Agenten, die nicht reagieren, laufende Tests, Git-Hooks und unter Windows sämtliche Kindprozesse. Auch wer DEVwerft beendet, lässt keinen Agenten mehr zurück
- **Codex:** startet in der Stufe „Selbstständig“ wieder und schreibt dabei weiter nur im Projekt.
- **Mein Produkt:** Im ersten Durchlauf mit einem echten Modell fielen Schwächen auf. Kosten fortgesetzter Unterhaltungen zählten mehrfach, bei vielen Tests kamen die Fehler nicht beim Agenten an, und eine fehlende Anmeldung führte zu vergeblichen Anläufen statt zu einer Rückfrage.
- **Vorbereitende Skripte:** Prüfungen führen jetzt auch `pretest` und `prebuild` eines Projekts aus. Vorher fehlten erzeugte Dateien, und fertige Teile galten als fehlerhaft.
- **OpenCode 1 und 2:** „Nur lesen“ und „Vorsichtig“ ändern nichts mehr außerhalb des Projekts, auch nicht über Verweise oder Einstellungen, die ein fremdes Projekt mitbringt. OpenCode 2 nutzt immer das gewählte Modell, auch wenn sein eigener Hintergrunddienst schon läuft.
- **Ruhe, wenn du anhältst:** Solange ein Produkt entsteht oder angehalten ist, sucht DEVwerft dort nicht mehr von selbst nach Ideen.
- **Einrichtung:** Läufe im Hintergrund richten für die Ideensuche nichts mehr ein. Kann Claude Code nicht sagen, was schon da ist, fragt DEVwerft nach, statt die Grundausstattung doppelt zu installieren. Automatische Prüfungen des Agenten kommen nur noch mit deiner Zustimmung dazu.
- **Abhängigkeiten mit pnpm:** Die Übersicht zeigt jetzt auch Aktualisierungen innerhalb des erlaubten Bereichs, vorher nur neue Hauptversionen.
- **Kein Abo zur Auswahl:** Unter „Modelle“ stand ein „DEVwerft-Abo“, das es noch nicht gibt. Die Auswahl ist weg, eigene Server stehen an erster Stelle.
- **Eigene Modelle:** Ein Modell im eigenen Netz lässt sich ohne Zugangsschlüssel eintragen. Claude Code mit eigenem Modell zählt keine erfundenen Kosten mehr zu deinem Budget.

## [0.1.0] – 23.12.2026

Die erste Version von DEVwerft: Du sagst, was du haben möchtest. DEVwerft plant, lässt bauen, prüft und pflegt es, und alles bleibt auf deinem Rechner.

*The first version of DEVwerft: you say what you would like to have. DEVwerft plans it, has it built, checks it and looks after it, and everything stays on your computer. The app and the handbook are available in English.*

### Neue Funktionen

- **Mein Produkt:** von der Idee in eigenen Worten zur fertigen, gepflegten Software, mit gesicherten Ständen zum Zurückgehen
- **Online stellen:** das fertige Produkt nach deinem Okay veröffentlichen, bei Netlify, auf dem eigenen Webspace oder als Ordner
- **Sechs Agenten:** Claude Code, Codex, Kimi Code, OpenCode, Gemini CLI und Qwen Code, von DEVwerft eingerichtet
- **Feature bauen:** geführter Ablauf mit Plan, Tests, Umsetzung, Review und Abschluss-Prüfung, auch aus Issues und der Roadmap
- **Parallele Agenten:** jeder in seiner eigenen Arbeitskopie
- **Prüfen, Dateien, Git und Terminal:** alles zum Ansehen, Bearbeiten und Sichern von Code, mit Hilfe bei Konflikten
- **Nach einer Sitzung prüfen:** das Ergebnis einer freien Sitzung führt mit „Änderungen prüfen“ direkt zu den Änderungen des Agenten
- **Git-Dienste:** GitHub, GitLab, Gitea und Forgejo, Bitbucket und Azure DevOps, auch selbst gehostet
- **Roadmap und Ideen:** Planung, die sich mit Git abgleicht, und Vorschläge für nächste Schritte
- **Design:** Aussehen der gebauten Software wählen und jederzeit wechseln
- **Repo-Pflege:** Abhängigkeiten, Sicherheit, Branches, Reviews und Releases, auf Wunsch per Autopilot
- **Sicherung und Spiegel:** Projekte täglich sichern, in einen neuen Ordner wiederherstellen und auf Wunsch zu weiteren Git-Diensten spiegeln
- **Modelle:** eigene Server anbinden, Agenten vergleichen, Verbrauch und Budget im Blick
- **Schutz deines Rechners:** Agenten arbeiten abgeschottet und sehen nur das Projekt und ihre Werkzeuge, ohne Einrichtung und ohne Docker
- **Handbuch:** auf Deutsch und Englisch, direkt in der App

### Bekannte Grenzen

- Die Begleiter-App fürs Handy muss man noch selbst bauen.
- Unter Windows sind Agenten nur teilweise abgeschottet.
- Rückfragen während der Arbeit stellt bisher nur Claude Code.
- Einige Meldungen erscheinen auch in der englischen Oberfläche noch auf Deutsch.
