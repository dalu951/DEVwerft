# Code ansehen, prüfen und sichern

Dieses Kapitel ist für alle, die selbst in den Code schauen möchten. In „Mein Produkt“ brauchst du es nicht.

## Prüfen

Unter **Prüfen** siehst du, was ein Agent geändert hat, Abschnitt für Abschnitt.

- **Annehmen** legt den Abschnitt für den nächsten Commit bereit.
- **Ablehnen** setzt ihn zurück. Das lässt sich rückgängig machen.
- **Kommentieren** sammelt Anmerkungen, auch zu einzelnen Zeilen. „Rückmeldung an den Agenten“ schickt sie gebündelt als nächsten Auftrag.

Ist eine freie Sitzung fertig, führt dich „Änderungen prüfen“ im Ergebnis direkt hierher.

## Dateien

Unter **Dateien** findest du den Dateibaum, einen Editor und die Suche im ganzen Projekt, auch mit Ersetzen. Markdown und Bilder zeigt die Vorschau.

- Strg+S speichert, Strg+P öffnet eine Datei über ihren Namen, Strg+F sucht in der Datei. Auf dem Mac nimmst du ⌘ statt Strg.
- Ändert ein Agent eine Datei, die du gerade bearbeitest, fragt DEVwerft, welche Fassung gelten soll.

## Git

Git merkt sich jeden Stand deines Projekts. Unter **Git** machst du das Wichtigste ohne Befehle:

- Änderungen ansehen, bereitstellen und als Commit sichern, auch den letzten Commit ändern
- Branches anlegen und wechseln
- Änderungen im Stash zur Seite legen und zurückholen
- mit dem Server abgleichen: Holen, Pull und Push
- Branches zusammenführen, per Merge oder Rebase, und einzelne Commits übernehmen

Gibt es Konflikte, zeigt DEVwerft beide Fassungen nebeneinander. Du wählst eine, nimmst beide oder klickst auf „Agent löst Konflikte“. Bis zum Abschluss ist nichts endgültig, „Abbrechen“ stellt den alten Stand wieder her.

## Dienste

Unter **Dienste** verbindest du GitHub, GitLab, Gitea oder Forgejo, Bitbucket und Azure DevOps, auch selbst gehostete.

1. Klicke auf „Konto verbinden …“ und wähle den Dienst.
2. Erstelle beim Dienst ein Zugangstoken. Welche Rechte es braucht, steht direkt am Feld.
3. Füge es ein und klicke auf „Prüfen und verbinden“.

Danach kannst du Repositories klonen, Pull Requests öffnen, kommentieren und zusammenführen sowie Issues anlegen.

## Terminal

Unter **Terminal** startest du erkannte Aufgaben deines Projekts mit einem Klick oder öffnest eine normale Eingabezeile. Startet dabei eine Website, zeigt DEVwerft sie gleich daneben.

Nach einem Neustart von DEVwerft siehst du oben „Beim letzten Mal offen“. Dort öffnest du einzelne Terminals oder alle wieder, oder du verwirfst die Liste. Von selbst startet nichts, und die Ausgabe wird nicht gespeichert.
