# ADR-0131: Lizenzen der Pakete zeigen und Lizenztexte mitliefern

- **Status:** angenommen (2026-12-31), ergänzt ADR-0044 und ADR-0092
- **Kontext:** Wer sein Produkt verkauft, muss wissen, ob ein Paket Pflichten mitbringt. Die Repo-Pflege prüfte
  keine Lizenzen. Auch harmlose Lizenzen wie MIT verlangen, dass ihr Text beim Weitergeben dabei ist, und gebaute
  Seiten enthielten ihn nicht.
- **Optionen für die Angaben:** `cargo deny`, `license-checker` und ähnliche je Paketwelt (weitere Programme, die
  Nutzer installieren müssten) · beim Verzeichnis im Netz nachfragen (verrät die Pakete, geht nicht offline) ·
  lesen, was in Sperrdateien und installierten Paketen steht
- **Optionen für zusammengesetzte Angaben:** eigener Leser · die Kiste `spdx`, die auch `cargo deny` nutzt
- **Entscheidung:**
  - **Quellen** (`care::licenses`): Sperrdateien von npm und Composer, dazu die Pakete selbst, wo der Paketmanager sie
    ablegt. Nichts wird installiert oder abgefragt. Go kennt keine Angabe, dort zählt der Lizenztext, wenn jeder
    Text im Paket eindeutig erkannt ist.
  - **Drei Gruppen:** *unproblematisch* verlangt höchstens Name und Lizenztext, *bringt Pflichten mit* mehr, alles
    andere ist *unklar*. Unproblematisch ist nur, was in einer festen Liste steht. Eine unbekannte Kennung, ein
    unbekannter Zusatz oder eine fehlende Angabe ist nie „in Ordnung“.
  - **Bei „oder“ gilt die günstigste Wahl, bei „und“ alles.** Listen heißen bei npm und Composer „oder“. Bei Python und
    Ruby ist das nicht festgelegt, dort gilt „und“. Der Schrägstrich heißt nur bei Cargo „oder“.
  - **`spdx` liest nur die Ausdrücke.** Seine ungenauen Namen bleiben aus: Sie vergleichen nur Wortanfänge.
  - **Lizenztexte gehen mit:** Gebaute Seiten bekommen `third-party-licenses.txt`, außer das Produkt bringt die Datei
    selbst mit. Versionen stehen nicht darin, aus demselben Grund, aus dem die Stückliste nicht online geht. Für
    andere Programme speichert man dieselbe Datei in der Repo-Pflege.
  - **Nur ein Hinweis:** Nichts wird blockiert, und überall steht, dass es keine Rechtsberatung ist.
  - Die Stückliste nennt die Lizenzen ebenfalls.
- **Grenzen:**
  - Auch Werkzeuge zum Bauen zählen mit. Welche Pakete in der fertigen Seite stecken, lässt sich nicht sicher sagen:
    Bei Vite stehen auch mitgelieferte unter `devDependencies`. Die Texte sind deshalb eher zu viele als zu wenige,
    und die Namen der Werkzeuge stehen öffentlich darin.
  - DEVwerft glaubt den Angaben der Pakete. Schriften, Bilder und kopierter Code ohne Paket fehlen.
  - Pakete, die hier nicht installiert sind, bleiben außer bei npm und Composer unklar. Bei Python gelten nur `.venv` und
    `venv` im Projekt, bei Ruby `vendor/bundle` und `GEM_HOME`. Yarn ohne `node_modules` (PnP) wird nicht gelesen.
  - Produkte mit eigenem Server bekommen keine Datei: Sie gehen ohne Pakete hinaus, der Server holt sie selbst samt
    ihren Lizenztexten.
- **Folgen:** Ein neuer Leser in `care::lockfiles` braucht hier eine Quelle, sonst bleiben seine Pakete unklar. Eine
  Lizenz gilt erst als unproblematisch, wenn sie jemand in die Liste einträgt.
