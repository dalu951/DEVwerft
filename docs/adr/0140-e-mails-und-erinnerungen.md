# ADR-0140: Produkte erinnern, und E-Mails gehen nur vom Server hinaus

- **Status:** angenommen (2026-12-31), ergänzt ADR-0064, ADR-0108 und ADR-0129
- **Kontext:** „Morgen ist Training“ sollte von selbst ankommen. Der Baustein „Anmeldung“ kannte weder Versand noch
  etwas, das zu einer bestimmten Zeit geschieht.
- **Entscheidung:**
  - **Erinnerung am Eintrag:** Wer einen Eintrag ändern darf, stellt Tag und Uhrzeit ein. Dann bekommt jedes Mitglied
    der Gruppe eine Nachricht in der App. Dafür braucht es keinen Zugang und keinen Server.
  - **E-Mail nur mit `PUBLIC_URL`,** also nur auf dem Server. Vorschau, Probelauf, Probe und Handy-Code starten ohne sie
    und haben deshalb keinen Versand. Links in E-Mails führten dort ohnehin ins Leere.
  - **Über das Postfach des Betreibers** (SMTP), eingetragen in `.env` neben `compose.yaml`. DEVwerft bekommt den Zugang
    nie. Nennt ihn ein Agent in `.devwerft/keys.json`, lehnt die Endkontrolle das ab. Im Protokoll steht von Antworten
    des Mailservers nur die Nummer, denn manche wiederholen darin die Anmeldung.
  - **Genau einmal:** Erinnerung löschen und Nachrichten anlegen ist eine Transaktion. Unmittelbar bevor der Mailserver
    den Text bekommt, steht „übergeben“ in der Datenbank. Bricht es vorher ab, folgt ein neuer Versuch. Bricht es danach
    ab, wird nicht wiederholt, und die App zeigt „Ankunft unklar“.
  - **Nur mit Zustimmung:** Jeder schaltet E-Mails selbst ein und bestätigt seine Adresse. Sonst ließe sich eine fremde
    eintragen. Jede E-Mail enthält einen Link zum Abbestellen, der ohne Anmeldung gilt. Beide Links wirken erst nach
    einem Klick auf der Seite, weil manche Postfächer Links von selbst öffnen.
  - **Obergrenze:** 100 am Tag, änderbar mit `MAIL_LIMIT`. Bestätigungen dürfen höchstens die Hälfte verbrauchen. Was
    älter als 24 Stunden ist, geht nicht mehr hinaus. Nimmt der Mailserver die Anmeldung nicht an, wartet die App
    5, 15 und dann je 60 Minuten.
  - **Eigener kleiner SMTP-Teil** (`server/mail.js`), weil die Bausteine ohne Pakete auskommen. Ohne Verschlüsselung
    schickt er kein Passwort, außer an denselben Rechner. Betreff und Text sind Base64, so kann kein Eintrag eine
    Kopfzeile einschleusen.
  - **Zeitsteuerung** (`server/jobs.js`): eine Schleife alle 30 Sekunden. Was fällig ist, steht in der Datenbank.
  - **Die Probe (`stranger::trial`)** legt künftige Zeitpunkte in die Zukunft. Sonst würde ihr Testeintrag fällig, das
    Produkt änderte ihn selbst, und es sähe nach einem fremden Eingriff aus.
- **Verworfen:**
  - *Zugang im Schlüsselbund von DEVwerft (ADR-0129):* Dann bekäme ihn auch die Vorschau.
  - *`nodemailer`:* bewährt, wäre aber das erste Paket im Baustein.
  - *Versanddienst mit Schlüssel:* noch ein Konto, und die Adressen der Mitglieder gingen an einen weiteren Anbieter.
- **Grenzen:** Nur einmalige Erinnerungen, keine wöchentlichen. Der eigene Rechner verschickt nie E-Mails. Kein Zugang
  über OAuth, deshalb gehen Outlook.com und Hotmail nicht. „Angenommen“ heißt nicht „im Posteingang“, Rückläufer liest die
  App nicht. Den Zugang trägt man auf dem Server von Hand ein. Wer Zugriff auf den Server hat, kann ihn lesen. Baut ein
  Agent einen eigenen Versand, gelten diese Regeln nur, soweit er sich an die Anleitung hält. Geprüft mit nachgebautem
  Mailserver, die Verschlüsselung einmal von Hand mit eigenem Zertifikat, nie mit einem echten Anbieter.
- **Folgen:** Bestehende Produkte bleiben unverändert. Neue Nachrichten an Menschen gehen über `messages.tell`, neue
  Aufgaben nach Zeit über `startJobs`.
