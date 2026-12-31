# {{name}}

Eine Web-App, die ihre Einträge in einer eigenen Datenbank auf deinem Rechner speichert. Sie braucht
weder ein Konto bei einem Anbieter noch Internet.

## Starten

```sh
npm start
```

Danach im Browser `http://localhost:3000` öffnen. Nötig ist Node.js ab Version 22.13, sonst nichts.

## Gut zu wissen

- **Deine Daten** liegen im Ordner `data/`. Zum Sichern das Programm beenden und den Ordner kopieren.
- **Tabellen:** Unter „Tabelle einlesen oder speichern“ kommen Listen aus Excel als CSV-Datei hinein und wieder
  heraus. Text, den Excel als Formel ausführen würde, bekommt beim Speichern ein `'` davor.
- **Nur dieser Rechner:** Die App hat keine Anmeldung. Deshalb antwortet sie niemandem sonst, auch
  nicht im eigenen WLAN. Sollen andere sie nutzen, muss zuerst eine Anmeldung eingebaut werden.
