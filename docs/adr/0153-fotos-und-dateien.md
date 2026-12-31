# ADR-0153: Fotos und Dateien in Produkten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0064, ADR-0069, ADR-0108 und ADR-0143
- **Kontext:** Ein Foto zur Pflanze, ein Beleg zur Ausgabe: Die Bausteine „Daten“ und „Anmeldung“ kannten keine
  Dateien. Baut jeder Agent das selbst, sind drei Fehler üblich: Hochgeladenes läuft als Seite mit den Rechten der
  App, eine erratene Adresse genügt, und Fotos verraten den Wohnort.
- **Entscheidung:**
  - **Ablage neben der Datenbank:** Die Tabelle `files` sagt, zu welchem Eintrag etwas gehört, der Inhalt liegt in
    `data/files/<Kennung>`. Kopien beim Zurückgehen (`vault`), die geschützte Sicherung und die Kopie fürs Handy nehmen
    `data/` schon immer ganz mit. Ein Name von außen wird nie zu einem Pfad.
  - **Rechte wie beim Eintrag:** Jede Abfrage prüft `ALLOWED` oder `WRITABLE`. Fremde hören 404, Lesende beim Ändern 403.
    Der Browser fragt bei jedem Anzeigen nach (`no-cache` mit `etag`), damit nach dem Abmelden nichts bleibt.
  - **Es zählt der Inhalt, nicht der Name:** Nur JPEG, PNG und WebP, erkannt an ihrem Inhalt, öffnet der Browser. Alles
    andere geht als `application/octet-stream` mit `attachment` hinaus. Dazu kommen `nosniff` und eine eigene Richtlinie
    mit `sandbox`. HTML und SVG nimmt der Server nicht an. Als Text umbenannt wird HTML gespeichert, nie geöffnet.
  - **Aufnahmeort weg, zweimal:** Der Browser verkleinert Fotos auf 1920 Bildpunkte und dreht sie richtig herum. Der
    Server verlässt sich nicht darauf und behält nur die Teile, die das Bild braucht (`server/photos.js`).
  - **Obergrenzen:** 10 MB je Datei, 20 je Eintrag, 1000 MB zusammen (`FILES_LIMIT_MB`), je Konto die Hälfte davon.
  - **Löschen heißt löschen:** Ein Trigger merkt sich jede gelöschte Zeile in `_files_gone`, auch wenn Eintrag, Gruppe
    oder Konto verschwinden. Nach jeder Änderung und bei jedem Start entfernt das Produkt den Inhalt. Dateien, zu denen
    nur die Zeile fehlt, bleiben liegen: Sonst löschte eine zurückgelegte ältere Datenbank alle neueren Fotos.
  - **Der Fremdenblick (`stranger::trial`)** legt zu seiner Zeile in `files` einen Inhalt an, versucht ihn als Fremder zu
    lesen und zu löschen und lädt als Fremder und als Lesender etwas hoch. Bekommt nicht einmal der Besitzer den Inhalt,
    gilt die Tabelle als nicht geprüft.
- **Verworfen:**
  - *Inhalt in der Datenbank:* einfacher aufzuräumen, aber jede Umstellung legt eine volle Kopie der Datenbank an, und
    die wüchse um alle Fotos.
  - *Bildpaket wie `sharp`:* wäre das erste Paket im Baustein und bringt Programmteile je Betriebssystem mit.
  - *HEIC annehmen:* Kaum ein Browser zeigt es an, und der Server könnte den Aufnahmeort nicht sicher entfernen.
- **Grenzen:** Aus PDF- und Office-Dateien wird nichts entfernt, auch kein Aufnahmeort aus Fotos darin. Es gibt keine
  Prüfung auf Viren, keine Videos und keine kleinen Vorschaubilder, die Liste lädt die verkleinerten Fotos ganz. Jede
  Datenkopie enthält alle Dateien, mit vielen Fotos bleiben unter der Grenze von 2 GB also weniger alte Kopien. Die
  Kopien, die das Produkt selbst vor Umstellungen anlegt, enthalten nur die Datenbank. Geprüft mit Chromium und
  nachgebauten Fotos, nie mit einem echten iPhone, Safari oder Firefox.
- **Folgen:** Bestehende Produkte bleiben unverändert. Weitere Stellen für Dateien gehen über `server/storage.js`, nie
  über einen eigenen Ordner. In `entries.js` nimmt `extendRows` jetzt mehrere Ergänzungen an.
