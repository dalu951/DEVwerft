# ADR-0145: Produkte kopieren und als Vorlage nutzen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039
- **Kontext:** Wer eine Liste für den Sportverein gebaut hat und eine ähnliche für den Chor braucht, musste von vorn
  beginnen, mit neuem Plan, neuem Bau und neuen Kosten. Den Ordner von Hand zu kopieren nimmt Einträge, Schlüssel und
  die Verbindung zur veröffentlichten Seite mit, und „Mein Produkt“ kennt die Kopie nicht.
- **Optionen:** den Ordner kopieren und danach aufräumen (was man vergisst, geht mit) · eine eigene Bibliothek von
  Vorlagen (mehr Verwaltung, als der Weg braucht) · ein neues Projekt aus dem gesicherten Stand in Git
- **Entscheidung:** Ein neues Projekt aus dem gesicherten Stand (`journey::Copying`).
  - **Mit geht, was in Git steht.** Ein Klon des Hauptstands bringt genau das Geprüfte mit. Was `.gitignore` ausnimmt,
    also Einträge und `.env`, ist gar nicht erst dabei. Aus dem Klon fallen auch versehentlich Eingechecktes heraus:
    `.env`-Dateien, SQLite-Datenbanken, der Ordner `data` der Bausteine und `.netlify`. Zugangsdaten im Code halten
    das Kopieren an.
  - **Eigener Verlauf.** Das Repository beginnt neu, ohne Remote. Plan, Stände, Pflegebericht und „Was bisher geschah“
    des Originals gehören nicht dazu. Produktbild, Idee samt deren Anhängen, Agent und aufgehobene Klickwege schon.
  - **Eigener Name.** DEVwerft ersetzt ihn dort, wo er sicher das Produkt meint: Titel, Hauptüberschrift, Manifest,
    Paketname und Name des Servers in `compose.yaml`. Sonst ersetzte die Kopie auf demselben Server das Original.
    Überall sonst kann „Rezepte“ auch einfach ein Wort sein. Der Agent erfährt den alten Namen mit jedem Auftrag.
  - **Kein Rest, kein Erbe.** Gebaut wird in einem Zwischenordner daneben, erst die fertige Kopie bekommt ihren Namen.
    Scheitert das Eintragen, verschwindet alles wieder. Ist unter demselben Pfad noch etwas von einem früheren Produkt
    aufgehoben, etwa die Adresse im Netz, braucht die Kopie einen anderen Namen.
  - **Nur ein fertiges Produkt, an dem nichts ansteht.** Das Original wird dabei nur gelesen.
  - **Einmal prüfen, nicht neu bauen.** Die Kopie beginnt bei der Endkontrolle. Ohne Wunsch und ohne Fund braucht das
    keinen Agenten. „Was soll anders sein?“ wird ihr erster Wunsch.
  - **Freigaben gelten weiter,** wenn das Original freigegeben ist und keine offenen Änderungen hat (ADR-0051).
- **Grenzen:** Speichert ein ganz eigener Server Einträge in anderen Dateien als SQLite und stehen die in Git, gehen sie
  mit. Hat das Produkt auf der Seite einen anderen Namen als in DEVwerft, bleibt der alte dort stehen, bis man ihn sich
  anders wünscht. Produkte mit eingebundenen Repositories (Submodule) lassen sich nicht kopieren. Stürzt der Rechner
  mittendrin ab, kann ein Ordner `.devwerft-kopie-…` liegen bleiben. Wie viele Kopien ein Kontingent verträgt, sagt
  DEVwerft nicht. Nicht mit einem echten Modell erprobt. Kopieren geht nur am Rechner, nicht vom Handy.
- **Folgen:** Was künftig je Projektpfad gespeichert wird und eine Kopie nichts angeht, muss `Copying::vacant` kennen.
