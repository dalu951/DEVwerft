# E-Mails verschicken

Erinnerungen stehen immer in der App. Damit sie auch per E-Mail ankommen, trägst du auf dem Server dein eigenes
Postfach ein. Auf deinem Rechner und in der Vorschau verschickt die App nie eine E-Mail.

## So geht es

1. Nimm am besten ein eigenes Postfach nur für diese App. Wer Zugriff auf den Server hat, könnte das Passwort lesen.
2. Lege auf dem Server eine Datei mit dem Namen `.env` an. Hat DEVwerft die App dorthin gebracht, gehört sie in ihren
   Ordner unter `/opt/devwerft/apps`, sonst neben `compose.yaml`. Trage ein:

   ```sh
   SMTP_HOST='mail.gmx.net'
   SMTP_PORT='465'
   SMTP_USER='mein-verein@gmx.de'
   SMTP_PASSWORD=''
   ```

   Das Passwort kommt zwischen die Striche. Enthält es selbst einen solchen Strich, nimm ein anderes.
3. Klicke in DEVwerft auf „Noch einmal übertragen“ oder starte die App mit demselben Befehl wie beim ersten Mal.
4. Öffne in der App „Konto“, schalte „E-Mails“ ein und öffne den Link, den du bekommst.

Gib die Datei `.env` nie weiter und lade sie nicht zu einem Git-Dienst hoch.

## Bei deinem Anbieter

- **GMX:** `mail.gmx.net`. Erlaube vorher in den E-Mail-Einstellungen den Zugriff über POP3 und IMAP.
- **Gmail:** `smtp.gmail.com`. Du brauchst die Bestätigung in zwei Schritten und ein App-Passwort, das normale geht nicht.
- **Outlook.com und Hotmail:** Geht nicht, Microsoft nimmt hier kein Passwort mehr an.
- **Andere:** Such in der Hilfe nach „SMTP“ oder „Postausgangsserver“. Die App verschlüsselt immer, mit Port 465 oder 587.

## Gut zu wissen

- **Nur mit Zustimmung:** Jeder schaltet E-Mails selbst ein und bestätigt seine Adresse. In jeder E-Mail steht ein Link
  zum Abbestellen.
- **Höchstens 100 E-Mails am Tag.** Mit `MAIL_LIMIT='50'` änderst du das. Der Rest folgt am nächsten Tag. Was dann älter
  als 24 Stunden ist, steht nur noch in der App.
- **Anderer Absender:** Mit `MAIL_FROM='info@mein-verein.de'`, wenn dein Anbieter das erlaubt.
- **Genau einmal:** Eine E-Mail geht nie zweimal hinaus. Bricht die Verbindung ab, während der Mailserver sie annimmt,
  steht in der App „Ankunft unklar“.
- **Es kommt nichts an?** Wer die App betreibt, sieht unter „Konto“, was der Mailserver meldet. Sieh auch im Spam-Ordner nach.
