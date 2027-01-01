# {{name}}

Eine Web-App mit eigenen Konten. Wer sich anmeldet, sieht die eigenen Einträge und die seiner Gruppen. Alles liegt in
einer Datenbank auf deinem Rechner oder deinem Server, ohne Konto bei einem Anbieter.

## Starten

```sh
npm start
```

Danach im Browser `http://localhost:3000` öffnen und ein Konto anlegen. Nötig ist Node.js ab
Version 22.13, sonst nichts. So erreicht die App nur dieser Rechner.

## Online stellen

Am einfachsten bringt DEVwerft die App mit „Veröffentlichen“ auf deinen eigenen Server. Von Hand geht es auch:
Du brauchst einen Server mit Docker und eine Domain, die auf ihn zeigt. Kopiere diesen Ordner dorthin und starte
darin:

```sh
DOMAIN=notizen.example.de docker compose up -d --build
```

Den Link für dein erstes Konto bekommst du dort mit:

```sh
DOMAIN=notizen.example.de docker compose exec app node server/invite.js
```

Das Zertifikat für https kommt von allein. Eine neue Fassung startest du mit demselben Befehl, die
Daten bleiben erhalten.

## Gut zu wissen

- **Deine Daten** liegen lokal im Ordner `data/`. Zum Sichern das Programm beenden und den Ordner
  kopieren. Auf dem Server liegen sie im Docker-Volume `data`.
- **Tabellen:** Unter „Tabelle einlesen oder speichern“ kommen Listen aus Excel als CSV-Datei in die gewählte
  Gruppe und wieder heraus. Text, den Excel als Formel ausführen würde, bekommt beim Speichern ein `'` davor.
- **Fotos und Dateien:** Unter jedem Eintrag hängst du Fotos, PDF, Texte und Office-Dateien an, je höchstens 10 MB.
  Fotos werden verkleinert, Aufnahmeort, Kamera und Uhrzeit fallen dabei weg. In anderen Dateien bleibt alles, wie es
  ist. Alle zusammen belegen höchstens 1000 MB, mit `FILES_LIMIT_MB=5000` davor mehr. Sie liegen in `data/files/` und
  gehören zur Datenbank daneben: Kopiere immer den ganzen Ordner `data/`. In einer Tabelle stehen sie nicht.
- **Gemeinsam benutzen:** Leg eine Gruppe an und schick den anderen den Einladungslink. Er gilt sieben Tage
  und für bis zu 20 Menschen. Einträge in „Nur für mich“ sieht niemand sonst.
- **Rechte:** In jeder Gruppe darf jemand verwalten, eintragen oder nur lesen. Wer verwaltet, wählt das beim
  Einladungslink und später bei den Mitgliedern. Mindestens eine Person verwaltet die Gruppe.
- **Konto sperren:** Wer das erste Konto hat, sperrt andere unter „Konto“. Sie sind sofort überall abgemeldet, ihre
  Einträge bleiben, und das Freigeben macht alles rückgängig.
- **Konto löschen:** Jeder löscht sein eigenes unter „Konto“, auf Wunsch auch alles, was er in Gruppen eingetragen hat.
- **Neue Konten gibt es nur mit Einladung.** Soll sich jeder ein Konto anlegen können, der die Adresse
  kennt, starte die App mit `OPEN_SIGN_UP=yes`.
- **Erinnerungen:** Unter jedem Eintrag stellst du mit „Erinnern“ Tag und Uhrzeit ein. Dann sehen alle in der Gruppe
  eine Nachricht. Auf dem Server kommt sie auf Wunsch auch per E-Mail. Wie du dein Postfach einträgst, steht in
  [E-MAILS.md](E-MAILS.md).
- **Passwort vergessen:** Wer das erste Konto hat, erstellt unter „Konto“ einen Link für ein neues Passwort
  und gibt ihn weiter. Für das eigene hilft am Rechner
  `npm run new-password -- name@beispiel.de`, auf dem Server
  `docker compose exec app node server/reset-password.js name@beispiel.de`, dort mit `DOMAIN` davor wie oben.
- **Fehler im Betrieb** zählt die App in ihrer Datenbank, damit DEVwerft sie abholen kann: Art, Stelle im
  Quelltext und Adresse, nie Eingaben oder Konten. Das geschieht nur im Paket, das DEVwerft anlegt.
- **Etwas stimmt nicht:** Unter diesem Knopf melden Angemeldete, was nicht klappt, höchstens fünfmal am Tag. DEVwerft
  holt Text, Seite und Zeit ab, ohne Konto, und zeigt sie dir. Nach 30 Tagen löscht die App die Meldungen. Den Knopf
  gibt es nur im Paket, das DEVwerft anlegt, denn sonst liest niemand mit.
