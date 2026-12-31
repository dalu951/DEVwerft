# ADR-0132: Sicherung vorschlagen, mit Passwort schützen und den Rückweg proben

- **Status:** angenommen (2026-12-31), ergänzt ADR-0042
- **Kontext:** Sicherungen liegen ab Werk auf demselben Rechner. Wer das nicht von Hand ändert, verliert bei einem
  Defekt Projekt und Sicherung zugleich. Auf einer externen Festplatte kann sie jeder lesen, der sie findet. Und ob sich
  eine Sicherung zurückspielen lässt, zeigte sich bisher erst im Ernstfall.
- **Optionen für die Verschlüsselung:** das Repository als Ganzes verschlüsseln (jeder Stand schriebe alles neu) ·
  restic oder Borg mitliefern (fremdes Programm auf drei Systemen, eigenes Format neben dem bisherigen) · ein
  verschlüsselnder Git-Remote-Helfer (verlangt GPG oder ein eigenes Programm) · Git-Packs einzeln mit `age` verschlüsseln
- **Entscheidung:**
  - **Vorschlag:** Ist das erste Produkt fertig, fragt „Mein Produkt“ einmal, wohin gesichert werden soll, und danach, ob
    mit Passwort. Wer ablehnt oder schon einen Ordner gewählt hat, wird nicht mehr gefragt. Liegt der Ordner auf
    demselben Laufwerk, steht das da.
  - **Format:** `age` (Crate `age`, ohne die alten Verfahren). Je Projekt ein Ordner mit `verzeichnis.age` (Name, Ort,
    Stände), `<nummer>.pack.age` (Git-Pack mit allem, was seit dem vorigen neu ist) und `<nummer>.liste.age` (dessen
    Objekte). Gleiche Inhalte belegen so weiter nur einmal Platz. Nach 50 Teilen oder 30 entfernten Ständen fasst
    DEVwerft alles neu zusammen. Zusammengesetzt wird nur in einem Arbeitsordner auf dem eigenen Rechner. Auch die
    Ordnernamen verraten nichts.
  - **Zwei Schlüssel:** Verschlüsselt wird an einen zufälligen Schlüssel. Nur er ist mit dem Passwort verschlossen und
    liegt so neben den Sicherungen (`schluessel-<kennung>.age`, doppelt). Offen liegt er allein im Schlüsselbund. Deshalb
    sichert DEVwerft ohne Nachfrage, ein neues Passwort braucht keine neue Sicherung, und auf einem anderen Rechner
    genügt der Ordner mit dem Passwort.
  - **Nie ersatzweise offen:** Fehlt der Schlüssel im Schlüsselbund, hält die Sicherung an und fragt nach dem Passwort.
  - **Vergessen heißt verloren:** Das steht vor dem Einschalten da, und man bestätigt, das Passwort notiert zu haben.
  - **Altes bleibt lesbar:** Beim Einschalten verschlüsselt DEVwerft auch, was offen im Ordner liegt. Die offene Fassung
    geht erst, wenn sich die neue vollständig zurücklesen ließ. Was sich nicht umstellen lässt, bleibt und wird genannt.
    Nach dem Ausschalten bleiben die geschützten Stände liegen und lesbar.
  - **Einträge der Produkte:** Mit Passwort kommt auch der Datenordner der Bausteine mit (ADR-0064), kopiert über
    `vault`. Ohne Passwort nicht, denn darin stehen Angaben von Menschen.
  - **Probe:** Nach der ersten Sicherung und dann einmal im Monat spielt DEVwerft sie in einem Probeordner zurück. `git`
    rechnet jedes Objekt aller Stände nach, der neueste Stand wird Datei für Datei verglichen. Je Minute läuft höchstens
    eine Probe, und keine, während ein Agent arbeitet.
  - **Beschädigt heißt ersetzen:** Auf eine beschädigte Sicherung ließe sich nichts aufbauen. Sie kommt unter neuem Namen
    beiseite, eine neue entsteht und wird gleich geprobt. Ein volles oder abgezogenes Laufwerk gilt nicht als Schaden.
- **Grenzen:**
  - `.env`, Stashes und lose Dateien über 100 MB fehlen weiter (ADR-0042).
  - Wer den Ordner sieht, erkennt Zahl, Größe und Zeit der Dateien. Von gelöschten offenen Fassungen können auf manchen
    Laufwerken Reste wiederherstellbar sein.
  - Ein geändertes Passwort gilt nicht für Kopien, die jemand vom Ordner gemacht hat.
  - Zum Sichern liest DEVwerft den ganzen Projektordner neu, zum Zurückholen alle Teile.
  - Ist die Datenbank beim Kopieren gesperrt, entsteht der Stand ohne die Einträge und nennt sie als fehlend.
- **Ohne DEVwerft lesen** (mit `age` ab 1.3 und Git):

  ```bash
  age -d schluessel-….age > schluessel.txt             # fragt nach dem Passwort
  age -d -i schluessel.txt …/verzeichnis.age           # Stände und ihre Verweise
  git init --bare alles.git
  for teil in …/*.pack.age; do age -d -i schluessel.txt "$teil" | git -C alles.git index-pack --stdin; done
  git -C alles.git branch gerettet <id hinter „stand“ aus dem Verzeichnis>
  ```
