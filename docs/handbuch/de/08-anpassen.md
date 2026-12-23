# Agenten und Modelle anpassen

DEVwerft funktioniert ohne diese Einstellungen. Hier holst du mehr heraus.

## Einrichtung

Unter **Einrichtung** siehst du, welche Agenten bereit sind. Außerdem stellst du Sprache, helles oder dunkles Erscheinungsbild, den Standard-Agenten und den Ordner für neue Projekte ein.

Neben jeder Version steht „geprüft“ oder „ungeprüft“. DEVwerft testet seine Zusammenarbeit mit den Agenten regelmäßig. Agenten erscheinen aber so oft neu, dass deine Version schon neuer sein kann als die letzte Prüfung. Steht dort „ungeprüft“, ist das deshalb kein Fehler, und der Agent startet wie immer. Klappt etwas nicht, sieh zuerst nach einem Update von DEVwerft. Geprüft wird unter Linux.

## Skills

**Skills** sind Fähigkeiten, die ein Agent bei der Arbeit nutzt, etwa für eine Programmiersprache oder für Sicherheit. Suche, lies die Beschreibung und installiere mit einem Klick, für alle Projekte oder nur für das aktuelle.

## MCP-Server

**MCP-Server** geben Agenten zusätzliche Werkzeuge, zum Beispiel Zugriff auf GitHub, Datenbanken oder Dokumentation. Wähle einen aus dem Katalog oder trage einen eigenen ein. Ein MCP-Server kann sehen, was der Agent ihm schickt. Nimm nur solche, denen du vertraust.

## Eigene Modelle

Normalerweise nutzt jeder Agent die Anmeldung bei seinem Anbieter. Unter **Modelle** bindest du stattdessen eigene an:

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

Nicht jeder Agent kann mit jedem Server sprechen. DEVwerft zeigt, was zusammenpasst. Gemini CLI nutzt nur die eigene Anmeldung.

## Modelle vergleichen

Ebenfalls unter **Modelle** lässt du Agenten und Modelle dieselben Übungsaufgaben lösen. So siehst du, welches zuverlässig ist, wie lange es braucht und was es kostet. Geübt wird in eigenen kleinen Projekten, nie in deinen.

## Gelernt

Mit „Aus der Arbeit lernen“ merken sich die Agenten, wie in einem Projekt gearbeitet wird. Unter **Gelernt** bestätigst du, was davon zur Regel wird. Die Regeln stehen in der Datei `AGENTS.md` und gelten für alle Agenten. Eigene Regeln trägst du dort auch selbst ein.

## Wissen aus dem Ludmanager

Wer ein Ludmanager-Abo hat, kann Notizen und Entscheidungen von dort in die Forschung vor einem Feature einfließen lassen. Den Schlüssel findest du im Ludmanager unter Einstellungen. Ohne Abo funktioniert alles andere genauso.
