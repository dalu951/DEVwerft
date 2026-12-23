# {{name}}

Eine Web-App mit eigenen Konten. Wer sich anmeldet, sieht nur die eigenen Einträge. Alles liegt in
einer Datenbank auf deinem Rechner oder deinem Server, ohne Konto bei einem Anbieter.

## Starten

```sh
npm start
```

Danach im Browser `http://localhost:3000` öffnen und ein Konto anlegen. Nötig ist Node.js ab
Version 22.13, sonst nichts. So erreicht die App nur dieser Rechner.

## Online stellen

Du brauchst einen eigenen Server mit Docker und eine Domain, die auf ihn zeigt. Kopiere diesen Ordner
dorthin und starte darin:

```sh
DOMAIN=notizen.example.de docker compose up -d --build
```

Das Zertifikat für https kommt von allein. Eine neue Fassung startest du mit demselben Befehl, die
Daten bleiben erhalten.

## Gut zu wissen

- **Deine Daten** liegen lokal im Ordner `data/`. Zum Sichern das Programm beenden und den Ordner
  kopieren. Auf dem Server liegen sie im Docker-Volume `data`.
- **Passwort vergessen:** `npm run new-password -- name@beispiel.de` vergibt ein neues. Auf dem
  Server: `docker compose exec app node server/reset-password.js name@beispiel.de`. E-Mails
  verschickt die App nicht.
- **Fehler im Betrieb** zählt die App in ihrer Datenbank, damit DEVwerft sie abholen kann: Art, Stelle im
  Quelltext und Adresse, nie Eingaben oder Konten. Das geschieht nur im Paket, das DEVwerft anlegt.
- **Jeder kann ein Konto anlegen,** der die Adresse kennt. Fremde Einträge sieht er nicht.
