# Repo-Pflege: aktuell und sicher bleiben

Software altert, auch wenn niemand sie anfasst. Unter **Pflege → Repo-Pflege** hält DEVwerft dein Projekt in Ordnung.

## Was gepflegt wird

- **Branches:** Findet Erledigtes und Liegengebliebenes. Gelöschtes kannst du zurückholen.
- **Abhängigkeiten:** Findet neue Versionen der Bausteine. „Sicher aktualisieren“ arbeitet auf einem eigenen Branch. Das klappt mit Rust, JavaScript, Go, Python, PHP und Ruby.
- **Sicherheit:** Gleicht die Bausteine mit bekannten Sicherheitslücken ab und sucht nach Schlüsseln und Passwörtern im Code und in älteren Ständen.
- **Issues & PRs:** Schlägt Labels vor und findet, was lange liegt.
- **Reviews:** Ein Agent prüft eingehende Pull Requests. Du entscheidest, was als Kommentar abgeschickt wird. Versteckter Text geht nicht an den Agenten, sondern wird dir angezeigt. Einen solchen Pull Request gibt DEVwerft nicht von sich aus frei. Große Pull Requests prüft der Agent in Teilen, siehe unten.
- **Releases:** Bereitet eine neue Version vor, samt Liste der Änderungen. „Veröffentlichen“ überträgt sie zu deinem Git-Dienst. Der Autopilot nimmt dir das Vorbereiten ab, siehe unten.
- **Codegesundheit:** Zeigt, was sich im Code angesammelt hat, und lässt auf Wunsch etwas davon aufräumen, siehe unten.

## Große Versionssprünge

Eine neue Hauptversion passt oft nicht mehr zu deinem Code. „Sicher aktualisieren“ lässt sie deshalb aus. Unter „Abhängigkeiten“ steht daneben „Umstellen …“. Das geht mit Rust, JavaScript und Python.

1. Du wählst den Agenten und klickst auf „Umstellung starten“.
2. DEVwerft legt eine eigene Kopie auf dem neuesten Stand an und prüft, ob vorher alles läuft. Fehlen Prüfungen oder sind sie rot, endet es hier, ohne dass der Agent etwas kostet.
3. Der Agent liest die Umstiegsanleitung und die Stellen, an denen dein Projekt das Paket nutzt, und plant kleine Schritte.
4. DEVwerft hebt die Version an, der Agent ändert den Code. Danach laufen alle Prüfungen.
5. Zum Schluss wird nach Resten der alten Version gesucht.

Wird die Umstellung unterbrochen, etwa durch „Anhalten“, eine Nutzungsgrenze oder weil DEVwerft beendet wurde, wähle „Jetzt fortsetzen“. Fertige Schritte bleiben, nur der angefangene beginnt neu. Hat sich der Hauptbranch inzwischen geändert, wird er zuerst eingearbeitet. Passt er nicht mehr zu den fertigen Schritten, beginnt die Umstellung von vorn, und das steht dann dabei. „Verwerfen“ löscht Kopie und Zwischenstand.

Klappt alles, klickst du auf „Pull Request vorschlagen“. Klappt es nicht, steht da, woran es lag. Dein Projekt bleibt in beiden Fällen, wie es war. Prüfungen sehen nicht alles, zum Beispiel nicht das Aussehen. Probiere das Ergebnis deshalb aus, bevor du es übernimmst.

## Große Pull Requests

Passt ein Pull Request nicht in einen Durchgang, prüft dein Agent ihn in Teilen und führt die Ergebnisse zusammen. Vorher zeigt DEVwerft, wie viele Läufe es höchstens werden und was sie ungefähr kosten. Los geht es erst mit „Prüfung starten“, und mit „Anhalten“ hörst du jederzeit auf.

- **Was geprüft ist:** Im Ergebnis stehen alle geprüften Dateien und die ausgelassenen mit dem Grund. Fehlt etwas Wichtiges, gibt DEVwerft den Pull Request nicht frei.
- **Zweite Meinung:** Wähle unter „Reviews“ einen zweiten Agenten. Beide prüfen unabhängig, danach sagt jeder einmal, was er von den Befunden des anderen hält. Wo sie sich widersprechen, siehst du beide Seiten und entscheidest. Das kostet mindestens doppelt so viel.
- **Automatische Prüfung:** Ohne dich prüft DEVwerft von sehr großen Pull Requests nur einen Teil und schreibt dazu, was fehlt. „Erneut prüfen“ holt mehr nach.

Auch von Hand gibt es eine Obergrenze von rund einer Million Zeichen. Was darüber hinausgeht, steht als ausgelassen im Ergebnis.

## Kommentare in Pull Requests

Haben andere etwas zu deinem Pull Request angemerkt, klappst du im Reiter „Reviews“ darunter „Kommentare“ auf. Das geht mit allen Git-Diensten, die du unter **Verbindungen → Dienste** verbindest.

1. Hake an, was der Agent erledigen soll, und starte ihn mit dem Knopf darunter. Er bessert in einer eigenen Kopie nach und entwirft zu jeder Anmerkung eine Antwort.
2. Steht dort „Wartet auf deine Freigabe“, liest du mit „Änderungen ansehen“, was sich am Code geändert hat. Die Antworten passt du an, wie du magst.
3. Mit „Freigeben und senden“ überträgt DEVwerft die Änderungen und schreibt die Antworten. Vorher wird nichts gesendet. „Verwerfen“ löscht beides.

- **Selbst antworten:** „Antworten“ und „Als erledigt markieren“ gehen auch ohne Agent.
- **Prüfungen:** DEVwerft installiert in der Kopie die Pakete deines Projekts und lässt danach deine Tests laufen. Installationsskripte bleiben aus, und für neue Pakete aus dem Pull Request gilt die Wartefrist. Steht dort „nicht gelaufen“, nennt DEVwerft den Grund. Sieh dir die Änderungen dann genauer an.
- **Zugangsdaten:** Stehen welche in den Änderungen, sendet DEVwerft nicht.
- **Kopien von anderen:** Kommt ein Pull Request aus einem Fork, kannst du nur selbst antworten.
- **Ältere Gitea-Versionen** kennen „erledigt“ nicht. Antworten erscheinen dort als allgemeiner Kommentar mit Zitat.

## Neue Pakete

Bausteine aus dem Netz heißen Pakete. Manchmal schmuggelt jemand Schadcode in eine neue Version, und Agenten erfinden gelegentlich Paketnamen. DEVwerft ist deshalb vorsichtig.

- **Wartefrist:** Neue Versionen übernimmt DEVwerft erst nach drei Tagen, denn bis dahin fällt Schadcode meist auf. Im Reiter „Abhängigkeiten“ siehst du, was noch wartet und bis wann. Unter „Wartefrist für neue Versionen“ stellst du die Dauer für alle Projekte ein.
- **Sicherheitskorrekturen:** Schließt eine Version eine bekannte Lücke, kommt sie sofort. In „Mein Produkt“ hebt DEVwerft betroffene Pakete selbst an und prüft danach alles. Erst wenn das nicht klappt, kümmert sich der Agent darum.
- **Neues vom Agenten:** Fügt ein Agent beim Bauen ein Paket hinzu, sieht DEVwerft nach, ob es existiert, wie alt es ist und ob es als Schadsoftware gemeldet wurde. Besteht es nicht, muss der Agent eine andere Lösung finden, bevor Tests und Builds laufen. Klappt das nicht, hält der Ablauf an und nennt dir das Paket und den Grund.
- **Grenzen:** In freien Sitzungen und im Terminal wird nicht geprüft. Pakete, die direkt aus Git oder von einer Internetadresse kommen, prüft DEVwerft auch nicht.

Beim Aktualisieren laufen keine Installationsskripte. Fehlt danach einem Node-Projekt etwas, hilft `npm rebuild` im Terminal.

### Python, PHP, Ruby und Yarn

Für diese Sprachen braucht DEVwerft das Werkzeug, das dein Projekt schon benutzt: uv, Poetry, pip, Composer, Bundler oder Yarn. Es arbeitet abgeschottet an einer Kopie, und nur die Datei mit den festen Versionen kommt zurück.

- **Fehlt das Werkzeug**, lässt DEVwerft diesen Teil aus und sagt es dir. Alles andere wird trotzdem aktualisiert.
- **Danach installieren:** DEVwerft ändert nur die Versionsdatei. Hol dir die neuen Pakete wie gewohnt, zum Beispiel mit `uv sync`, `composer install` oder `bundle install`.
- **Noch nicht dabei:** Pipenv, PDM und Pakete aus privaten Verzeichnissen mit Anmeldung.

## Autopilot

Der Autopilot erledigt die Prüfungen nach Zeitplan. Er ist aus, bis du ihn im Reiter „Autopilot“ für ein Projekt einschaltest.

- Vorher holt er die neuesten Commits von deinem Git-Dienst. Dein Ordner bleibt dabei unverändert. Klappt das Holen nicht, prüft er, was da ist, und vermerkt es im Verlauf.
- Er meldet sich nur, wenn etwas Neues ansteht.
- Er vergleicht die Anleitungen für Agenten, etwa `AGENTS.md`, mit deinem Projekt. Nennen sie Befehle oder Dateien, die es nicht mehr gibt, meldet er die Zeile. Sonst probiert ein Agent Dinge, die nicht klappen können.
- Auf Wunsch schlägt er Updates als Pull Request vor. Zusammenführen entscheidest du, solange du es ihm nicht erlaubst.
- Verpasste Termine holt er nach, sobald der Rechner wieder läuft.
- Auf Wunsch läuft DEVwerft beim Schließen im Infobereich weiter oder startet mit dem Rechner.

### Wenn ein Update die CI rot macht

Alle Updates kommen in einem Vorschlag. Damit ein störrisches Paket die anderen nicht aufhält, kümmert sich DEVwerft um seine eigenen Vorschläge. Der Schalter „Vorschläge zerlegen und frisch halten“ ist an, sobald der Autopilot Updates vorschlagen darf.

- **Störendes Paket finden:** Wird die CI rot, startet DEVwerft die roten Prüfungen einmal neu, denn es könnte Zufall sein. Bleiben sie rot, probiert es die Hälfte der Pakete, dann die Hälfte davon, bis es das Paket kennt.
- **Der Rest geht weiter:** Das Paket steht danach unter „Zurückgelegt“, mit den roten Prüfungen. Alles andere bleibt im selben Vorschlag. DEVwerft versucht es wieder, sobald eine andere Version erscheint, oder mit „Wieder zulassen“.
- **Begrenzte Kosten:** Je Vorschlag gibt es dafür höchstens zehn weitere CI-Läufe. Zahlst du bei deinem Git-Dienst nach Minuten und dauert deine CI lange, schalte es lieber aus.
- **Veraltete Vorschläge:** Gibt es einen Konflikt mit dem Hauptzweig oder ist ein Vorschlag eine Woche alt, baut DEVwerft ihn auf dem neuesten Stand neu. Eine schon erteilte Freigabe kann dabei verfallen.
- **Deine Arbeit bleibt:** Liegt auf dem Zweig ein Commit von dir oder machst du einen Entwurf daraus, lässt DEVwerft die Finger davon.
- **Nicht immer eindeutig:** Hängen Pakete aneinander, legt DEVwerft sie zusammen zurück. Findet es keines, bleibt der ganze Vorschlag für dich liegen. Bei Bitbucket geht das alles nicht.

### Updates selbst zusammenführen lassen

Mit „Geprüfte Updates selbst zusammenführen“ verschwinden harmlose Updates von allein aus der Liste. Der Schalter gilt nur für dieses Projekt und ist aus, bis du ihn umlegst.

- **Nur eigene Vorschläge:** DEVwerft führt nur zusammen, was der Autopilot selbst vorgeschlagen hat und seitdem niemand verändert hat.
- **Nur kleine Schritte:** Steckt eine neue Hauptversion darin, bleibt der Vorschlag für dich liegen.
- **Nur bei grüner CI:** Ohne CI geschieht nichts. Verlangt dein Repository eine Freigabe, wartet DEVwerft darauf.
- **Danach schaut es nach:** Wird die CI auf dem Hauptzweig rot, bekommst du eine Mitteilung und die Rücknahme als Vorschlag. Der Schalter geht dann aus, bis du ihn wieder umlegst.
- **Verlauf:** Dort stehen jedes zusammengeführte Update und bei offenen Vorschlägen der Grund fürs Warten.
- **Achtung bei automatischem Veröffentlichen:** Geht dein Projekt bei jeder Änderung am Hauptzweig von selbst online, gehen auch diese Updates online.
- **Bitbucket:** Dort bleibt es beim Vorschlag, weil der Dienst nicht zusichert, dass genau der geprüfte Stand zusammengeführt wird.

### Neue Versionen vorbereiten lassen

Fertige Verbesserungen nützen niemandem, solange sie nicht veröffentlicht sind. Der Schalter „Neue Versionen vorbereiten“ ist an, sobald der Autopilot läuft. Er gilt für Projekte, die schon einmal eine Version veröffentlicht haben.

- **Wann:** Bei einer Sicherheitskorrektur sofort, sonst ab zehn Änderungen oder wenn eine Verbesserung zwei Wochen liegt. Die CI auf dem Hauptzweig muss grün sein.
- **Was du bekommst:** Einen Vorschlag mit der neuen Nummer und der Liste der Änderungen. Kommt etwas dazu, wächst er mit.
- **Deine Worte bleiben:** Ändere auf dem Zweig oder in der Beschreibung, was du magst. DEVwerft ergänzt danach nur noch Neues.
- **Veröffentlichen kannst nur du:** Führe den Vorschlag zusammen, hol unter **Git** den neuesten Stand und lege die Version im Reiter „Releases“ an. Danach erscheint dort „Veröffentlichen“.
- **Lieber nicht?** Schließe den Vorschlag. DEVwerft meldet sich erst wieder, wenn genug Neues da ist.
- **Nicht überall:** Bei Bitbucket geht es nicht. Nutzt dein Projekt dafür schon ein eigenes Werkzeug wie Changesets oder release-please, hält sich DEVwerft heraus.

## Codegesundheit

Mit jeder Änderung sammelt sich etwas an: Code, den niemand mehr braucht, Gleiches an zwei Stellen, sehr lange Dateien. Alles davon macht die nächste Änderung langsamer und teurer. Der Reiter „Codegesundheit“ zeigt es dir und lässt es in kleinen Schritten aufräumen.

- **Was gemessen wird:** JavaScript und TypeScript auf dem Hauptzweig, auch in Svelte und Vue. Tests zählen nicht mit. Das geschieht auf deinem Rechner, ohne Agenten und ohne Kosten.
- **Unbenutzt:** Der Name kommt im ganzen Projekt nur dort vor, wo er entsteht.
- **Doppelt:** Mindestens acht gleiche Zeilen stehen an zwei Stellen.
- **Lange Dateien:** Mehr als 400 Zeilen Code in einer Datei.
- **Verlauf:** Er reicht sechs Monate zurück, auch wenn du DEVwerft erst seit heute benutzt.

### Etwas Kleines aufräumen lassen

Mit „Jetzt aufräumen“ räumt ein Agent eine Kleinigkeit auf, das Ungefährlichste zuerst. Er arbeitet in einer eigenen Kopie.

- **Nur mit Beweis:** Vorher müssen die Tests deines Projekts grün sein, oder es gibt Klickwege aus „Mein Produkt“, die im Browser klappen. Sonst beginnt DEVwerft gar nicht.
- **Danach prüft DEVwerft:** Alles, was vorher ging, muss noch gehen, und kein Test darf geändert sein. Wird der Code nicht messbar einfacher, verwirft DEVwerft das Ergebnis und nennt dir den Grund.
- **Was du bekommst:** Einen Vorschlag bei deinem Git-Dienst. Ist kein Konto verbunden, liegt die Kopie unter **Sitzungen** im Reiter „Parallel“. Übernehmen kannst nur du.
- **Einmal im Monat:** Öfter geht es nicht, damit du jeden Schritt in Ruhe ansehen kannst.
- **Von selbst:** Schalte im Reiter „Autopilot“ „Einmal im Monat etwas Kleines aufräumen“ ein und wähle, wer aufräumt. Das ist aus, bis du es einschaltest, denn der Agent verbraucht dein Abo oder Guthaben.
- **Wartet noch einer?** Solange der letzte Vorschlag offen ist, gibt es keinen neuen. Schließt du ihn, ist das in Ordnung.

## Eigene Automationen

Unter **Pflege → Automationen** schreibst du in eigenen Worten auf, was ein Agent regelmäßig für dich tun soll, zum Beispiel einen täglichen Bericht. Das Ergebnis steht unter „Wartet auf dich“.

1. Wähle „Neue Automation“ und schreib in einem Satz, was wann passieren soll, zum Beispiel „Jeden Montag um 8 die offenen Fragen zusammenfassen“. Auch auf ein Ereignis wie eine rote CI kann sie warten. Oder nimm eine der Vorlagen.
2. Ist etwas unklar, fragt DEVwerft nach. Eine Uhrzeit rät es nie.
3. Unter „So habe ich es verstanden“ stehen Zeitplan, Aufgabe und die nächsten drei Termine. Darunter änderst du alles einzeln, auch Agent, Freiheitsstufe und Grenzen. Dann wähle „Automation speichern“.
4. Mach einen „Probelauf“. Der Agent liest dabei nur und beschreibt, was er tun würde.
5. Schalte die Automation ein. Vorher läuft nichts von selbst.

- **Zeitplan:** Eine Automation läuft einmal am Tag an festen Wochentagen oder einmal im Monat, zum Beispiel am 1. oder am letzten Tag. Hat ein Monat den gewählten Tag nicht, gilt sein letzter. Alle zwei Wochen oder stündlich geht nicht, DEVwerft sagt dir das und fragt nach den Tagen.
- **Vorschlag von DEVwerft:** Gibst du an mindestens drei Tagen denselben Auftrag, steht hier „Das trägst du immer wieder auf“. „Automation ansehen“ öffnet das ausgefüllte Formular, mit „Nein, danke“ kommt nichts Ähnliches wieder. Es gibt höchstens einen Vorschlag in der Woche. Verglichen wird nur auf deinem Rechner und ohne Agent. Erkannt wird, was fast gleich formuliert ist. Unter **Wartet auf dich → Mitteilungen** schaltest du das mit „Automationen vorschlagen“ ab.
- **Satz nicht verstanden?** Findet DEVwerft keine Zeitangabe, kannst du deinen Agenten fragen. Er schlägt etwas vor und verbraucht dabei etwas Kontingent. „Selbst einstellen“ geht immer.
- **Ereignisse:** Eine Automation kann auf ein neues Issue, einen neuen Kommentar, einen zusammengeführten Pull Request oder einen fertigen CI-Lauf warten. Dafür muss das Projekt unter **Verbindungen → Dienste** verbunden sein. Jedes Ereignis zählt genau einmal, auch nach einem Neustart.
- **Produkt gestört oder wieder da:** Dafür beobachtet DEVwerft deine veröffentlichte Seite, siehe **Mein Produkt**. Eine Störung zählt einmal, egal wie lange sie dauert.
- **Neue Version:** Gemeint ist ein neuer Tag wie „v1.2.0“ in deinem Projekt. Vorabversionen zählen nicht.
- **Repo-Pflege fertig:** Jede Prüfung des Autopiloten zählt, auch wenn du sie mit „Jetzt prüfen“ selbst startest.
- **Nach einer anderen Automation:** Die nächste bekommt den Bericht der vorigen und arbeitet damit weiter. Höchstens drei folgen aufeinander, und im Kreis geht es nicht. Ist ein Lauf gescheitert oder war er nur ein Probelauf, startet die nächste nicht.
- **Änderungen** entstehen in einer eigenen Arbeitskopie. Du siehst sie unter **Sitzungen** im Reiter „Parallel“ und übernimmst sie selbst. Nach Zeitplan und bei Störungen des Produkts gelten dabei die Einstellungen, die du dort für Arbeitskopien gewählt hast. Ohne Einstellung installiert DEVwerft selbst die Pakete, die deine Tests brauchen. Bei allen anderen Ereignissen kommen Dateien wie `.env` nicht mit und es läuft keine Einrichtung.
- **Rechner aus:** Automationen laufen nur, solange der Rechner an ist und DEVwerft läuft. Danach wird höchstens ein versäumter Lauf nachgeholt. Brach DEVwerft mitten in einem Lauf ab, beginnt er nicht von selbst neu.
- **Nutzungsgrenze erreicht:** Der Lauf beginnt einmal von vorn, sobald dein Agent wieder arbeiten darf, auch nach einem Neustart von DEVwerft. Wann, steht bei der Automation, und mit „Doch nicht“ sagst du es ab. Kommt der nächste Termin vorher, gilt der. Neue Ereignisse warten so lange. Was der Agent schon geändert hatte, bleibt in seiner Arbeitskopie. Reicht das Kontingent auch beim zweiten Mal nicht, steht das unter „Wartet auf dich“.
- **Budget:** Zusätzlich zu deinem Budget unter **Agenten → Modelle** begrenzt du jede Automation für sich. Ein laufender Schritt wird nicht abgebrochen. Manche Agenten melden keine Kosten, dann helfen Tokens oder Läufe als Grenze.
- **Texte von anderen:** Issues, Kommentare, Protokolle und Berichte bekommt der Agent nur als Daten, versteckten Text entfernt DEVwerft. Befehle ausführen darf der Agent bei solchen Auslösern nicht. Auch Tests startet DEVwerft danach nicht, das machst du nach dem Ansehen selbst.
- **Nicht überall:** Kommentare gehen bei GitHub, GitLab, Gitea und Forgejo, Issues auch bei Azure DevOps. Bei Bitbucket gehen vom Dienst nur zusammengeführte Pull Requests und CI-Läufe.

## Sicherheitswache

Die Sicherheitswache im Reiter „Sicherheit“ sieht stündlich nach, ob neue Sicherheitslücken bekannt wurden, und prüft dann sofort deine Projekte. Auch sie ist aus, bis du sie einschaltest.

### Was geprüft wird

DEVwerft liest dafür die Sperrdateien deines Projekts. Darin steht, welche Bausteine in welcher Version verwendet werden. Das klappt mit Cargo, npm, pnpm, Yarn, Bun, Go, uv, Poetry, `requirements.txt`, Composer und Bundler. Was in Git steht, wird immer gelesen, auch wenn sein Ordner in `.gitignore` steht.

Was sich nicht prüfen lässt, steht unter „Nicht geprüft“ mit dem Grund, zum Beispiel weil eine Sperrdatei fehlt oder DEVwerft die Paketverwaltung noch nicht kennt. „Keine bekannten Probleme“ erscheint nur, wenn wirklich alles geprüft wurde.

### Verratene Schlüssel

Ein Schlüssel oder Passwort im Code ist nicht mehr geheim, auch wenn du ihn später herausnimmst: In älteren Ständen bleibt er lesbar. DEVwerft durchsucht deshalb auch alle früheren Commits. Einen Fund zeigt es im Reiter „Sicherheit“ unter „Verratene Schlüssel“ und bei deinem Produkt auch in „Mein Produkt“. Vom Schlüssel siehst du höchstens die letzten vier Zeichen.

Zu jedem Fund stehen drei Schritte da, für elf häufige Anbieter mit passender Seite und Anleitung:

1. **Neuen holen:** Erzeuge beim Anbieter einen Ersatz.
2. **Sicher eintragen:** In „Mein Produkt“ kommt er zu den Zugangsschlüsseln. Bei anderen Projekten trägst du ihn dort ein, wo dein Programm läuft, nie im Code.
3. **Alten sperren:** Sperre den alten beim Anbieter und klicke dann auf „Alter Schlüssel ist gesperrt“.

Erst dieser Klick erledigt den Fund. DEVwerft prüft nicht selbst nach, ob der alte wirklich gesperrt ist. Benutzt schon jemand Fremdes den Schlüssel, sperre ihn zuerst.

War es nur ein Beispiel oder Testwert, klicke auf „Kein echter Schlüssel“. Beides lässt sich unter „erledigt“ wieder öffnen. Den Verlauf umzuschreiben schlägt DEVwerft nicht vor, denn ein einmal verratener Schlüssel gilt als bekannt.

### Lizenzen

Fremde Bausteine darfst du benutzen, aber zu den Bedingungen ihrer Lizenz. Willst du dein Produkt verkaufen, sieh vorher im Reiter „Abhängigkeiten“ unter „Lizenzen der Pakete“ nach. DEVwerft ordnet dort jeden Baustein ein:

- **Unproblematisch:** Verlangt höchstens, dass Name und Lizenztext dabei sind.
- **Bringt Pflichten mit:** Verlangt mehr, zum Beispiel deinen eigenen Quellcode offenzulegen, oder schränkt die Nutzung ein.
- **Unklar:** Eine Angabe fehlt, oder DEVwerft kennt die Lizenz nicht. Oft hilft es, die Pakete deines Projekts zu installieren und auf „Neu prüfen“ zu klicken.

Mit „Lizenztexte speichern“ bekommst du eine Datei mit allen Lizenztexten, die du deinem Programm beilegst. Das ist ein Hinweis und keine Rechtsberatung. DEVwerft liest nur, was die Pakete selbst angeben, und hält dich von nichts ab.

### Stückliste

Fragt dich jemand, was in deiner Software steckt, zum Beispiel ein Kunde? Klicke im Reiter „Sicherheit“ auf „Stückliste speichern“. Du bekommst eine Datei mit allen fremden Bausteinen und ihren genauen Versionen, im verbreiteten Format CycloneDX.

- **Welcher Stand:** Sie gilt für das, was zuletzt gesichert wurde. Offene Änderungen zählen nicht.
- **Was fehlt:** Konnte DEVwerft etwas nicht erfassen, sagt es dir das, und es steht auch in der Datei.
- **Bleibt bei dir:** DEVwerft schickt die Liste niemandem. Stell sie nicht einfach ins Netz, denn sie verrät auch, welche Bausteine veraltet sind.

## Wenn die CI rot wird

CI nennt man die automatischen Prüfungen beim Git-Dienst. Schlagen sie fehl, zeigt DEVwerft das Protokoll. „Jetzt reparieren“ lässt einen Agenten die Ursache beheben. Mit „Rote CI selbst reparieren“ geschieht das von allein: auf Feature-Branches als weiterer Commit, auf dem Hauptbranch als Pull Request. Nach zwei erfolglosen Versuchen hört DEVwerft auf und meldet sich. Auch aus Protokollen entfernt DEVwerft versteckten Text, bevor ein Agent sie liest.

Nicht jeder rote Test ist ein echter Fehler. Deshalb startet DEVwerft die roten Prüfungen zuerst einmal neu. Werden sie grün, war es Zufall, und kein Agent ändert etwas. Bleiben sie rot, beginnt die Reparatur. Je Stand gibt es höchstens einen solchen Neustart. Könnte er etwas veröffentlichen, lässt DEVwerft ihn aus und repariert gleich.

Unter „Wackelige Tests“ siehst du, was ohne Änderung am Code mal rot und mal grün war. Ab dem dritten Mal kannst du mit „Test reparieren lassen“ einen Agenten die Ursache suchen lassen. Entfernt er dabei einen Test oder schaltet ihn ab, übernimmt DEVwerft die Änderung nicht. Erkennen kann es das bei Rust, JavaScript, TypeScript, Python und Go.

Von Hand startest du mit „Fehlgeschlagene Läufe neu starten“. Bei Bitbucket Data Center geht beides nicht, weil die CI dort außerhalb läuft.

## Sicherung

Unter **Sicherung** hebt DEVwerft frühere Stände aller Projekte auf, auch Änderungen, die noch nicht committet sind. Das läuft von Anfang an einmal am Tag, solange DEVwerft offen ist. Unter „Projekte automatisch sichern“ stellst du es auf „Jede Stunde“ oder schaltest es ab.

- **Ordner:** Zuerst liegt die Sicherung auf demselben Rechner. Mit „Ordner wählen“ nimmst du besser eine externe Festplatte oder einen Netzwerkordner. Ist das Laufwerk nicht da, meldet sich DEVwerft und holt die Sicherung später nach.
- **Alte Stände:** DEVwerft behält die zehn neuesten, dazu je einen für die letzten 14 Tage, 8 Wochen und 12 Monate.
- **Nicht dabei:** Dateien aus der Ignorierliste, etwa `.env`, und nicht committete Dateien über 100 MB. Einträge aus Produkten mit Datenbank sind nur mit Passwort dabei.

### Mit Passwort schützen

Liegt die Sicherung auf einer Festplatte, die verloren gehen kann, wähle „Mit Passwort schützen“. Danach ist im Ordner nichts mehr lesbar, auch keine Projektnamen. Was schon dort liegt, verschlüsselt DEVwerft mit.

- **Schreib das Passwort auf.** Vergisst du es, kann es niemand ersetzen. Bewahre es getrennt vom Laufwerk auf.
- **Auf diesem Rechner** fragt DEVwerft nicht danach. Der Schlüssel liegt im Schlüsselbund deines Betriebssystems.
- **Auf einem anderen Rechner** wählst du denselben Sicherungsordner und klickst auf „Passwort eingeben“.
- **Einträge deiner Produkte:** Hat ein Produkt eine Datenbank, sichert DEVwerft ihren Inhalt nur mit Passwort.
- „Passwort ändern“ gilt für alle Sicherungen im Ordner. Nach „Schutz ausschalten“ bleiben die geschützten liegen und brauchen weiter ihr Passwort.

### Rückweg proben

Einmal im Monat spielt DEVwerft jede Sicherung zur Probe zurück, vergleicht jede Datei und räumt danach auf. Ist eine beschädigt, legt es sie beiseite, beginnt eine neue und sagt dir Bescheid. Mit „Rückweg proben“ machst du das jederzeit selbst.

### Wiederherstellen

Klappe das Projekt auf und wähle bei einem Stand „Wiederherstellen“. Es entsteht immer ein neuer Ordner, deine vorhandenen Dateien bleiben unberührt. Auch gelöschte Projekte holst du so zurück.

### Spiegel

Ein Spiegel ist eine Kopie deines Projekts bei einem weiteren Git-Dienst. Es gibt ihn nur, wenn du ihn mit „Spiegel einrichten“ einschaltest. Verbinde das Konto vorher unter **Verbindungen → Dienste**.

- Wenige Minuten nach neuen Commits überträgt DEVwerft Branches und Tags. Nicht committete Dateien bleiben auf deinem Rechner.
- Was andere im Ziel geändert haben, überschreibt DEVwerft nicht. Gelöscht wird dort auch nichts.
- Sieht etwas nach Zugangsdaten aus, hält der Spiegel an. Vor dem ersten Übertragen durchsucht DEVwerft dafür auch alle älteren Commits, danach die neuen. Weiter geht es, sobald du den Fund unter „Verratene Schlüssel“ abgehakt hast.

### Speicherplatz

Ganz unten unter **Sicherung** steht, wie viel DEVwerft auf deiner Festplatte belegt und wofür. Deine Projektordner zählen nicht mit und werden nie aufgeräumt.

- **Von selbst** löscht DEVwerft nur alte Pakete in Arbeitskopien, in denen seit zwei Wochen nichts geschah, bei wenig Platz seit zwei Tagen. Sie werden bei Bedarf neu geladen. Mit „Alte Pakete von selbst löschen“ schaltest du das aus.
- **Auf Klick** löschst du die Pakete und Bauergebnisse aller Arbeitskopien, den Browser für den Probelauf, geladene Pakete der Agenten und ältere Kopien deiner Einträge.
- **Nie** gelöscht werden hier ungesicherte Arbeit, Pakete in Kopien, in denen gerade ein Agent arbeitet, und gemerkte Stände.

Sind weniger als 5 GB frei, warnt dich DEVwerft dort, wo du einen Bau beginnst.

### Auf einen neuen Rechner umziehen

Unter „Daten der App“ speicherst du Projektliste, Einstellungen, Produkte und Ideen in eine Datei und spielst sie auf dem neuen Rechner ein. Zugangsdaten sind nie dabei. Die Projekte selbst holst du aus dem Sicherungsordner. Wähle ihn dort unter **Sicherung** und gib das Passwort ein, falls er geschützt ist.
