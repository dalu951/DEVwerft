# Hilfe bei Problemen

## Kein Agent gefunden

- Öffne **Einrichtung**. Die Karte „Was noch fehlt“ zeigt, was dein Rechner braucht, und installiert es auf Klick.
- Hast du gerade selbst etwas installiert, klicke auf „Erneut prüfen“. Hilft das nicht, starte DEVwerft neu.

## Die Installation klappt nicht

- **Kein Internet:** Prüfe die Verbindung und klicke noch einmal auf „Für mich installieren“. Was schon geladen ist, bleibt erhalten.
- **Der Download kommt beschädigt an oder der Ordner ist gesperrt:** Meist steckt ein Virenscanner oder ein Firmennetz dahinter. Installiere das Fehlende dann von der Seite des Herstellers, die Links stehen in der Karte.
- **Die Anmeldung hängt:** Klicke auf „Der Browser hat sich nicht geöffnet?“. Zeigt der Browser einen Code, füge ihn in der Karte ein.

## Der Agent steht auf „Braucht dich“

Unter dem Agenten steht der Grund. Meist fehlt Node.js oder ist älter als Version 18. Unter **Einrichtung** holt „Für mich installieren“ eine passende Fassung.

## „Von DEVwerft installiert“ meldet, dass eine Fassung nicht läuft

DEVwerft hat eine neuere Fassung ausprobiert, sie startet auf deinem Rechner nicht. Die bisherige arbeitet weiter, du musst nichts tun. Hast du etwas geändert, zum Beispiel am Virenscanner, klicke auf „Noch einmal versuchen“.

## Der Agent bricht sofort ab

- Sieh unter **Einrichtung** nach, ob die Anmeldung fehlt. Bei anderen Agenten als Claude Code und Codex öffne den Agenten einmal im Terminal und melde dich dort an.
- Vielleicht ist dein Kontingent beim Anbieter aufgebraucht. In „Mein Produkt“ geht es dann von selbst weiter, in Sitzungen startest du später neu.
- Steht unter **Einrichtung** neben der Version „ungeprüft“, sieh nach einem Update von DEVwerft. Der Agent kann neuer sein, als DEVwerft ihn kennt.

## Das Modell auf meinem Rechner lädt nicht oder startet nicht

- **Der Download bricht ab:** Klicke noch einmal auf „Laden und einrichten“. Was schon da ist, wird nicht neu geladen.
- **Ollama startet nicht:** Ein anderes Programm belegt vielleicht den Anschluss 21434, oder ein Virenscanner sperrt es. Einzelheiten stehen in `ollama.log` im Ordner `lokale-modelle` von DEVwerft.
- **Deine Grafikkarte fehlt in der Anzeige:** Aktualisiere den Treiber und klicke auf „Noch einmal nachsehen“.

## Mein eigenes Modell vergisst alles oder macht Unsinn

Meist ist der Kontext des Servers zu klein. Klicke unter **Agenten → Modelle** auf „Modell prüfen“. DEVwerft nennt dir die passende Einstellung.

## Das Diktieren versteht mich nicht

- **Kein Ton:** Prüfe, ob das Mikrofon stummgeschaltet ist und in den Toneinstellungen deines Systems ausgewählt ist. Unter macOS und Windows musst du DEVwerft das Mikrofon erlauben, in den Systemeinstellungen unter Datenschutz.
- **Viele Fehler:** Prüfe die gewählte Sprache und sprich näher am Mikrofon. Das Sprachmodell „Genau“ versteht mehr.
- **Dauert zu lange:** Nimm das Sprachmodell „Schnell“ oder diktiere in kürzeren Stücken.
- **Prozessor zu alt:** Die Erkennung braucht einen Prozessor mit AVX2, das haben fast alle seit etwa 2015.

## „Mein Produkt“ kommt nicht weiter

- Wähle einen der beiden Vorschläge und klicke auf „So versuchen“.
- Passt keiner, wähle „Ich habe einen eigenen Tipp“ und schreib einen einfachen Hinweis, zum Beispiel was reicht oder was wegfallen darf.
- Mit „Weglassen und weiterbauen“ geht es ohne diesen Teil weiter. Du kannst ihn dir später noch einmal wünschen.

## Mir gefällt das Ergebnis nicht mehr

Öffne **Mein Produkt** und wähle unter „Gesicherte Stände“ einen früheren. Code, Daten und Plan gehen gemeinsam zurück. In anderen Projekten siehst du unter **Code → Git** den Verlauf aller Commits und unter **Sicherung** frühere Stände.

## Ohne Maus oder mit Bildschirmleser

DEVwerft lässt sich ganz mit der Tastatur bedienen: Der Tabulator führt weiter, Umschalt+Tab zurück, die Eingabetaste löst aus. Am schnellsten ist die Befehlspalette mit Strg+K, auf dem Mac Cmd+K. Unter Linux hält Orca getippte Buchstaben oft für eigene Befehle, dann kommen sie im Textfeld nicht an. Einfügen+Z schaltet das in Orca aus und wieder ein. Klemmt etwas mit deinem Bildschirmleser, melde es bitte.

## Zugangsdaten lassen sich unter Linux nicht speichern

DEVwerft braucht einen Schlüsselbund-Dienst, zum Beispiel GNOME-Schlüsselbund oder KWallet. Installiere und entsperre ihn, dann versuche es erneut.

## Der Git-Dienst begrenzt die Anfragen

Git-Dienste erlauben nur eine bestimmte Zahl von Anfragen je Stunde. Warte bis zur genannten Uhrzeit, so lange fragt DEVwerft dort auch im Hintergrund nicht mehr nach. Kommt die Meldung oft, nutzt vielleicht ein anderes Programm dasselbe Konto.

## DEVwerft ist nach dem Schließen noch da

Das ist Absicht, solange es ein Produkt baut oder pflegt oder der Autopilot an ist. Beenden kannst du es über das Symbol im Infobereich.

## Updates

Neue Versionen meldet DEVwerft unten links. „Installieren“ lädt sie und startet neu. Fehlt diese Anzeige, enthält deine Version keine automatischen Updates. Lade neue Versionen dann von der Release-Seite.

Deine Projekte, Produkte und Einstellungen bleiben bei jedem Update erhalten. Ein halbfertiges Produkt baut danach weiter.

## Ein Teil meiner Daten war beschädigt

Nach einem Stromausfall oder bei voller Festplatte kann eine Datei von DEVwerft unlesbar werden. Dann fängt nur dieser eine Bereich neu an, alles andere bleibt. Oben im Fenster steht, was betroffen ist. Gelöscht wird nichts: Unter „Wo liegt das?“ siehst du den Ordner mit dem alten Inhalt.

- **Zurückholen:** Unter **Sicherung** spielst du einen früheren Stand der App-Daten ein. DEVwerft legt jeden Tag einen ab.
- **Kein Agent startet:** Standen in der Datei dein Budget, deine Modelle oder der Schutz, wartet DEVwerft. Prüfe die Einstellungen und klicke auf „Verstanden“.

## Eine KI-Antwort melden

Schreibt ein Agent etwas Anstößiges oder Gefährliches, klicke unter **Einrichtung** auf „KI-Antwort melden“. Im Browser öffnet sich ein leeres Formular auf GitHub. Beschreibe dort, was passiert ist. DEVwerft schickt nichts mit, und was du absendest, ist für alle sichtbar.

## Einen Fehler melden

Ist DEVwerft abgestürzt, zeigt es dir beim nächsten Start einen Fehlerbericht. Sonst findest du ihn unter **Einrichtung** mit „Fehlerbericht ansehen“.

1. Lies den Bericht und lösche, was du nicht teilen möchtest. Schlüssel, Aufträge und Ordner sind schon entfernt.
2. „Auf GitHub melden“ kopiert den Bericht und öffnet ein Formular im Browser. Mit „Bericht kopieren“ kannst du ihn auch anders weitergeben.
3. Füge den Bericht dort ein und beschreibe, was du getan hast, was passiert ist und was du erwartet hast.

DEVwerft selbst sendet nichts. Was du auf GitHub absendest, ist für alle sichtbar. Füge keine Passwörter, Tokens oder privaten Code ein. Eine Sicherheitslücke meldest du bitte vertraulich, wie in der Datei SECURITY.md beschrieben.

## Kleines Wörterbuch

- **Agent:** Ein KI-Programm, das Dateien liest und ändert und Befehle ausführen kann.
- **Branch:** Ein eigener Arbeitsstand neben dem Hauptstand. Fertiges wird in den Hauptstand übernommen.
- **CI:** Automatische Prüfungen beim Git-Dienst.
- **Commit:** Ein gesicherter Stand mit kurzer Beschreibung.
- **Issue:** Ein Eintrag für einen Fehler oder Wunsch beim Git-Dienst.
- **Modell:** Das Sprachmodell, mit dem ein Agent denkt.
- **Pull Request:** Der Vorschlag, einen Branch in den Hauptstand zu übernehmen.
- **Repository:** Ein Projektordner samt seiner Git-Geschichte.
- **Token:** Zwei Bedeutungen: ein Zugangsschlüssel für einen Dienst, oder die Einheit, in der Modelle Text abrechnen.
