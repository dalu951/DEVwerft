# ADR-0133: Produkte mit Daten am eigenen Handy ausprobieren

- **Status:** angenommen (2026-12-31), ergänzt ADR-0109 und ADR-0064
- **Kontext:** ADR-0109 öffnet fertige Seiten für kurze Zeit im Heimnetz. Produkte mit eigener Datenbank
  waren ausgeschlossen: Der Baustein „Daten“ kennt keine Anmeldung, jeder mit dem Code käme an die Einträge.
  Gerade ein Haushaltsbuch oder eine Einkaufsliste will man aber in der Hand halten, bevor es fertig ist.
- **Entscheidung:**
  - **Ein eigener Lauf nur für die Freigabe (`share::Product`):** DEVwerft startet den gesicherten Stand
    abgeschottet (ADR-0043) aus der vorbereiteten Kopie, mit eigenem Datenordner und nur an `127.0.0.1`. Das
    Produkt selbst steht nie im Netz, seine Prüfung auf den eigenen Rechner bleibt unverändert.
  - **Nie die echten Einträge:** Das Handy beginnt leer oder, wenn der Mensch es wählt, mit einer Kopie.
    Vorgabe ist leer, weil die Verbindung unverschlüsselt ist. Kopiert wird über SQLite wie in ADR-0069. Mit
    dem Ende verschwindet der Datenordner samt allem, was am Handy eingegeben wurde.
  - **Der Code schaltet genau ein Gerät frei:** Der erste Aufruf löst ihn ein und bekommt ein neues Geheimnis
    als `HttpOnly`-Cookie. Danach gilt der Code für niemanden sonst. Das Cookie gilt nur von der Adresse, von
    der es geholt wurde, ein im WLAN mitgelesenes nützt einem anderen Gerät also nicht ohne Weiteres.
    Vorabladen durch den Browser löst nichts ein. „Neuer Code“ sperrt das bisherige Gerät aus, das Produkt
    läuft dabei weiter. Fertige Seiten ohne Daten bleiben bei der Regel aus ADR-0109.
  - **Eine Weiterleitung davor (`share::relay`):** Sie prüft Freigabe, `Host` und Herkunft (`Origin`), bevor
    das Produkt etwas erfährt. Danach setzt sie beides auf `localhost`, sonst lehnte das Produkt das Handy ab.
    Das Cookie der Freigabe bekommt es nicht zu sehen.
  - **Das Ende gilt sofort:** Beenden, Ablauf und das Schließen der App kappen auch laufende Verbindungen und
    beenden das Produkt.
  - **Mit Anmeldung immer leer:** Produkte mit Konten lassen sich auch ausprobieren, aber nie mit einer Kopie.
    Sonst tippte jemand sein echtes Passwort in eine unverschlüsselte Seite. Man legt am Handy ein Konto zum
    Ausprobieren an, und DEVwerft rät zu einem Passwort, das sonst nirgends gilt.
  - **Der Hinweis steht daneben:** Solange so ein Produkt offen ist, sagt die Karte, dass die Verbindung
    nicht verschlüsselt ist.
- **Verworfen:**
  - *Das laufende Produkt mit den echten Daten öffnen:* Ein Versehen am Handy träfe die einzigen Einträge.
  - *Das Produkt selbst ins Netz stellen und seine Prüfung lockern:* Der Schutz hinge dann an Code, den ein
    Agent geschrieben hat.
  - *Eine Zahl am Handy eintippen lassen:* mehr Arbeit ohne mehr Schutz, der Code trägt schon 128 zufällige Bit.
  - *Nach dem Ausprobieren die Einträge vom Handy übernehmen:* verlangt ein Zusammenführen zweier Datenbanken.
- **Grenzen:** Wer im WLAN mitliest, sieht Einträge und Eingaben, und wer dazu die Adresse des Handys
  vortäuscht, kommt auch hinein. Bekommt das Handy eine andere Adresse, braucht es einen neuen Code. Öffnet eine
  Scanner-App die Seite in ihrem eigenen Fenster, gilt die Freigabe nur dort. Ein anderes Netz zu wählen startet
  das Produkt neu, Eingaben vom Handy sind dann weg. Nach einem Absturz von DEVwerft kann die Kopie im
  Ordner für Temporäres liegen bleiben. Produkte mit einem eigenen Server, der nicht aus einem Baustein stammt,
  bleiben ausgeschlossen. WebSockets reicht die Weiterleitung nicht durch, die Bausteine nutzen keine.
