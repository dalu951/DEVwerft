# Code ansehen, prüfen und sichern

Dieses Kapitel ist für alle, die selbst in den Code schauen möchten. In „Mein Produkt“ brauchst du es nicht.

## Prüfen

Unter **Code → Prüfen** siehst du, was ein Agent geändert hat, Abschnitt für Abschnitt.

- **Annehmen** legt den Abschnitt für den nächsten Commit bereit.
- **Ablehnen** setzt ihn zurück. Das lässt sich rückgängig machen.
- **Kommentieren** sammelt Anmerkungen, auch zu einzelnen Zeilen. „Rückmeldung an den Agenten“ schickt sie gebündelt als nächsten Auftrag.

Ist eine freie Sitzung fertig, führt dich „Änderungen prüfen“ im Ergebnis direkt hierher.

### Testen die Tests wirklich etwas?

Grüne Tests beweisen wenig, wenn jemand welche gelöscht hat oder sie nichts bemerken. Deshalb sieht DEVwerft hier auf zwei Arten nach:

- **Verlorene Tests** stehen sofort da: entfernt, übersprungen oder so eingestellt, dass nur noch einer läuft. Verglichen wird auf einem eigenen Branch mit dem Hauptbranch, sonst mit dem letzten Commit. Das kann Absicht sein, deshalb hält DEVwerft nichts an. Nach einer freien Sitzung steht der Hinweis auch im Ergebnis.
- „Tests auf die Probe stellen“ baut in eine Kopie deines Projekts nacheinander kleine Fehler ein, zum Beispiel einen Vergleich verkehrt herum. Bemerkt kein Test den Fehler, siehst du die Stelle. Dazu kommen geänderte Zeilen, die kein Test ausführt. Du wählst, wie lange das höchstens dauert.

„Agent nachbessern lassen“ macht aus den Funden einen Auftrag für die freie Sitzung. Nicht jeder unbemerkte Fehler ist schlimm: Manche Änderung macht für niemanden einen Unterschied.

Die Fehler kommen nur in die Kopie, nie in dein Projekt, auch nicht nach einem Absturz. Einzelne Tests erkennt DEVwerft in Rust, JavaScript, TypeScript, Python und Go.

## Dateien

Unter **Code → Dateien** findest du den Dateibaum, einen Editor und die Suche im ganzen Projekt, auch mit Ersetzen. Markdown und Bilder zeigt die Vorschau.

- Strg+S speichert, Strg+P öffnet eine Datei über ihren Namen, Strg+F sucht in der Datei. Auf dem Mac nimmst du ⌘ statt Strg.
- Ändert ein Agent eine Datei, die du gerade bearbeitest, fragt DEVwerft, welche Fassung gelten soll.
- „Herkunft“ zeigt neben jeder Zeile, wer sie wann zuletzt geändert hat. Ein Klick darauf öffnet den Commit. Zeilen ohne Angabe sind noch in keinem Commit.
- „Dateiverlauf“ listet alle Commits, die diese Datei geändert haben, auch unter früheren Namen.

## Git

Git merkt sich jeden Stand deines Projekts. Unter **Code → Git** machst du das Wichtigste ohne Befehle:

- Änderungen ansehen, bereitstellen und als Commit sichern, auch den letzten Commit ändern
- Branches anlegen und wechseln
- Änderungen im Stash zur Seite legen und zurückholen
- mit dem Server abgleichen: Holen, Pull und Push
- Branches zusammenführen, per Merge oder Rebase, und einzelne Commits übernehmen

Gibt es Konflikte, zeigt DEVwerft beide Fassungen nebeneinander. Du wählst eine, nimmst beide oder klickst auf „Agent löst Konflikte“. Bis zum Abschluss ist nichts endgültig, „Abbrechen“ stellt den alten Stand wieder her. Stehen beim Zusammenführen oder Abschließen noch Konfliktzeichen in einer Datei, hält DEVwerft an und zeigt dir die Stelle. Bei einem normalen Commit weist es dich darauf hin.

Arbeitet gerade ein Agent im Projekt, wartet alles, was ihm den Branch wegnehmen würde: Wechseln, Pull, Merge und Rebase. Solange „Mein Produkt“ oder „Feature bauen“ läuft, gilt das auch für Commit, Verwerfen und Stash. DEVwerft sagt dir dann, wer arbeitet. Ansehen kannst du immer alles.

Der Verlauf zeigt alle Commits mit ihren Zweigen, auch in sehr großen Projekten. Oben wählst du „Alle Branches“ oder „Nur dieser Branch“. Ein Klick auf einen Commit zeigt, was er geändert hat.

## Fehler suchen

Etwas hat früher funktioniert und jetzt nicht mehr? Unter **Code → Git** findet „Fehler suchen“ den Commit, seit dem es nicht mehr geht.

1. Beschreibe, was schiefgeht, und nenne einen Befehl, der scheitert, solange der Fehler da ist, zum Beispiel einen Test.
2. Hast du keinen passenden Test, klicke auf „Agent einen Test schreiben lassen“. Neue Dateien, die dein Befehl nennt, nimmt DEVwerft in alle Stände mit. Ist der Test schon in einem Commit, trage ihn unter „Mehr einstellen“ bei „Dateien in alle Stände mitnehmen“ ein.
3. Klicke auf „Suche starten“. DEVwerft prüft frühere Stände und grenzt den Fehler Schritt für Schritt ein.
4. Beim Fund zeigt „Änderung ansehen“ den Commit. „Agent erklären lassen“ öffnet eine Sitzung, in der dein Agent die Ursache erklärt.

Die alten Stände laufen abgeschottet in einem eigenen Ordner. Dein Projekt und ungesicherte Änderungen bleiben unberührt. Ist der Schutz unter Windows nicht eingerichtet, steht das im Formular.

- **Lässt sich ein Stand nicht prüfen**, überspringt DEVwerft ihn. Dann bleiben manchmal mehrere Commits übrig.
- **Scheitern alte Stände aus einem anderen Grund**, trage unter „Mehr einstellen“ einen Text aus der Fehlermeldung ein.
- **Nicht möglich** ist die Suche mit Befehlen, die selbst Git brauchen. Das Ergebnis bleibt, bis du DEVwerft beendest.

## Regeln für Commits

Manche Projekte prüfen Commits mit Hooks, verlangen eine Signatur oder legen große Dateien in Git LFS ab. DEVwerft hält sich daran, auch wenn ein Agent, „Feature bauen“ oder der Autopilot den Commit macht. Unter der Commit-Schaltfläche steht vorher, was gilt.

- **Ein Hook lehnt ab:** Du siehst seine Begründung, und es entsteht kein Commit. Beim „Feature bauen“ bessert der Agent selbst nach. Hooks laufen abgeschottet und sehen nur dein Projekt.
- **Signieren klappt nicht:** Prüfe, ob dein Schlüssel in Git eingerichtet ist. Einen unsignierten Commit macht DEVwerft dann nicht.
- **Git LFS fehlt:** Installiere [Git LFS](https://git-lfs.com), dann landen große Dateien richtig im Projekt.
- **Submodul mit Änderungen:** Committe und pushe zuerst im Submodul, danach im Projekt.

## Dienste

Unter **Verbindungen → Dienste** verbindest du GitHub, GitLab, Gitea oder Forgejo, Bitbucket und Azure DevOps, auch selbst gehostete.

1. Klicke auf „Konto verbinden …“ und wähle den Dienst.
2. Erstelle beim Dienst ein Zugangstoken. Welche Rechte es braucht, steht direkt am Feld.
3. Füge es ein und klicke auf „Prüfen und verbinden“.

Danach kannst du Repositories klonen, Pull Requests öffnen, kommentieren und zusammenführen sowie Issues anlegen.

DEVwerft lädt bis zu 1.000 Einträge je Liste. Gibt es beim Dienst mehr, steht das darunter, und „Weitere laden“ holt den Rest. Die Suche findet nur, was geladen ist.

## Terminal

Unter **Code → Terminal** startest du erkannte Aufgaben deines Projekts mit einem Klick oder öffnest eine normale Eingabezeile. Startet dabei eine Website, zeigt DEVwerft sie gleich daneben.

Nach einem Neustart von DEVwerft siehst du oben „Beim letzten Mal offen“. Dort öffnest du einzelne Terminals oder alle wieder, oder du verwirfst die Liste. Von selbst startet nichts, und die Ausgabe wird nicht gespeichert.
