# Agenten und Modelle anpassen

DEVwerft funktioniert ohne diese Einstellungen. Hier holst du mehr heraus.

## Einrichtung

Unter **Einrichtung** siehst du, welche Agenten bereit sind. Außerdem stellst du Sprache, helles oder dunkles Erscheinungsbild, den Standard-Agenten und den Ordner für neue Projekte ein.

Neben jeder Version steht „geprüft“ oder „ungeprüft“. DEVwerft testet seine Zusammenarbeit mit den Agenten regelmäßig. Agenten erscheinen aber so oft neu, dass deine Version schon neuer sein kann als die letzte Prüfung. Steht dort „ungeprüft“, ist das deshalb kein Fehler, und der Agent startet wie immer. Klappt etwas nicht, sieh zuerst nach einem Update von DEVwerft. Geprüft wird unter Linux.

## Skills

Skills (**Agenten → Skills**) sind Fähigkeiten, die ein Agent bei der Arbeit nutzt, etwa für eine Programmiersprache oder für Sicherheit. Suche, lies die Beschreibung und installiere mit einem Klick, für alle Projekte oder nur für das aktuelle.

## MCP-Server

MCP-Server (**Agenten → MCP-Server**) geben Agenten zusätzliche Werkzeuge, zum Beispiel Zugriff auf GitHub, Datenbanken oder Dokumentation. Wähle einen aus dem Katalog oder trage einen eigenen ein. Ein MCP-Server kann sehen, was der Agent ihm schickt. Nimm nur solche, denen du vertraust.

## Modell auf deinem Rechner

Ein lokales Modell braucht kein Konto und kostet nichts pro Anfrage. Dafür braucht es einen starken Rechner. DEVwerft übernimmt die Einrichtung:

1. Öffne **Agenten → Modelle**. Unter „Modell auf deinem Rechner“ steht, was dein Rechner kann und welches Modell dazu passt.
2. Wähle den Agenten, der damit arbeiten soll.
3. Klicke auf „Laden und einrichten“. Daneben steht, wie viel geladen wird, meist 9 bis 40 GB.

DEVwerft lädt das Modell, startet es, prüft es und trägt es beim Agenten ein. Du kannst dabei weiterarbeiten. Hältst du an oder bricht die Verbindung ab, geht es beim nächsten Mal an derselben Stelle weiter.

**Reicht mein Rechner?** Als Faustregel:

| Rechner | Was geht |
|---|---|
| Grafikkarte mit 12 GB | kleine Änderungen |
| Grafikkarte mit 16 GB oder Mac mit 24 GB | überschaubare Aufgaben |
| Grafikkarte mit 24 GB | die meisten Aufgaben |
| Grafikkarte mit 48 GB oder Mac mit 64 GB | das stärkste Modell der Liste |

Darunter rät DEVwerft ab und sagt warum. Ohne passende Grafikkarte wartest du auf jeden Schritt viele Minuten. Auch ein gutes lokales Modell macht mehr Fehler als die großen Modelle der Anbieter.

- **Besteht das Modell die Prüfung nicht,** behält dein Agent seine bisherige Einstellung.
- **Ollama:** In diesem Programm läuft das Modell. Hast du ein aktuelles Ollama geöffnet, nutzt DEVwerft es. Sonst lädt es ein eigenes, das nur läuft, solange DEVwerft offen ist.
- **Wieder loswerden:** „Vom Rechner löschen“ beim Modell gibt den Platz frei.

## Eigene Modelle

Normalerweise nutzt jeder Agent die Anmeldung bei seinem Anbieter. Unter **Agenten → Modelle** bindest du stattdessen auch Modelle an, die schon auf einem Server laufen:

1. Klicke auf „Modell hinzufügen …“ und wähle die Art, etwa „Eigener Server“ für vLLM, Ollama, LM Studio und Ähnliches.
2. Trage Adresse und Zugangsschlüssel ein und klicke auf „Verbindung prüfen“.
3. Wähle unter „Verwendung“, welcher Agent welches Modell nutzt.

4. Klicke unter „Deine Modelle“ auf „Modell prüfen“, bevor du damit arbeitest.

Die Prüfung schickt festen Beispieltext an deinen Server und stellt fest, ob Agenten mit dem Modell arbeiten können:

- **Kontext:** Wie viel Text das Modell wirklich auf einmal liest. Viele Server kürzen zu lange Texte, ohne es zu melden. Empfohlen sind mindestens 64.000 Tokens, unter 32.000 kommen Agenten kaum zurecht.
- **Werkzeuge:** Ob das Modell Werkzeuge mehrmals hintereinander richtig aufruft.
- **Antwort in Teilen und Tempo:** Ob der Server laufend antwortet und wie schnell.
- **Bilder:** Ob das Modell Bilder versteht. Ein reines Textmodell ist trotzdem brauchbar, nur Bildschirmfotos kann es nicht ansehen.

Klappt etwas nicht, steht der nächste Schritt daneben, bei Ollama zum Beispiel die passende Einstellung. Reicht der Kontext, stellt DEVwerft ihn zusammen mit dem Zeitlimit für jeden Agenten passend ein. Änderst du Adresse oder Modell, prüfe erneut. Dasselbe gilt, wenn du am Server etwas umstellst.

Nicht jeder Agent kann mit jedem Server sprechen. DEVwerft zeigt, was zusammenpasst. Gemini CLI und Antigravity CLI nutzen nur die eigene Anmeldung.

## Konten

Manche Abos erlauben nur Arbeit, bei der jemand dabei ist. Wer sich nicht daran hält, riskiert eine Sperre. Unter **Agenten → Modelle**, Abschnitt „Konten“, siehst du für jeden Agenten, womit er angemeldet ist, was der Anbieter dazu sagt und wann das zuletzt geprüft wurde. Deine Zugangsdaten zeigt DEVwerft dort nicht.

- **„auch ohne dich“:** Automationen, CI-Reparaturen, Vorschläge, Prüfungen und vorgemerkte Arbeit starten von selbst.
- **„nur mit dir“:** Von selbst startet der Agent nicht. Was du anklickst, geht wie gewohnt. Hätte etwas starten sollen, steht der Grund unter **Wartet auf dich**.

Soll es trotzdem ohne dich weitergehen, wähle neben „Ohne Aufsicht stattdessen“ ein anderes Modell, etwa eines mit API-Schlüssel oder auf deinem Rechner. Es springt nur dann ein, wenn niemand dabei ist. Ohne deine Wahl nimmt DEVwerft keines, denn es könnte Geld kosten.

Erkennt DEVwerft die Anmeldung nicht oder ist die Regel unklar, gilt das Strengere. Die Angaben sind keine Rechtsberatung, maßgeblich sind die Bedingungen deines Anbieters.

## Modelle vergleichen

Ebenfalls unter **Agenten → Modelle** lässt du Agenten und Modelle dieselben Übungsaufgaben lösen. So siehst du, welches zuverlässig ist, wie lange es braucht und was es kostet. Geübt wird in eigenen kleinen Projekten, nie in deinen.

## Gelernt

Mit „Aus der Arbeit lernen“ merken sich die Agenten, wie in einem Projekt gearbeitet wird. Unter **Agenten → Gelernt** bestätigst du, was davon zur Regel wird. Die Regeln stehen in der Datei `AGENTS.md` und gelten für alle Agenten. Eigene Regeln trägst du dort auch selbst ein.

## Wissen aus dem Ludmanager

Wer ein Ludmanager-Abo hat, kann Notizen und Entscheidungen von dort in die Forschung vor einem Feature einfließen lassen. Den Schlüssel findest du im Ludmanager unter Einstellungen. Ohne Abo funktioniert alles andere genauso.
