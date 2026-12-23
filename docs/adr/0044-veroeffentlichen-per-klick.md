# ADR-0044: Fertiges Produkt per Klick veröffentlichen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0039
- **Kontext:** „Mein Produkt“ endet bisher auf dem eigenen Rechner. Wer das Ergebnis anderen
  zeigen will, müsste sich mit Hosting auskennen. Das Projekt selbst betreibt keine Server, und
  nichts darf ohne ausdrückliches Okay des Menschen online gehen.
- **Entscheidung:**
  - **Zwei getrennte Schritte (`devwerft_core::publish`):** „Vorbereiten“ baut und prüft nur auf
    dem Rechner. Danach zeigt DEVwerft, was wohin geht. Erst „Jetzt online stellen“ überträgt,
    und zwar genau den vorbereiteten Stand. Der Kern dazu liegt im Befehl, nicht nur im Knopf.
    Neue Fassungen gehen nie von selbst online, auch nicht nach der täglichen Pflege.
  - **Nur Gesichertes geht online:** Gebaut wird aus einer frischen Kopie eines Commits. Offene
    Änderungen, `.env`-Dateien und Unversioniertes sind darin nicht enthalten. Verlinkungen,
    versteckte Dateien, Projektdateien und Datenbanken werden ausgelassen, gefundene
    Zugangsdaten verhindern die Veröffentlichung.
    Der Bauschritt läuft abgeschottet (ADR-0043), immer mit den Standardregeln: Ausnahmen des
    Projekts gelten für die vorübergehende Kopie nicht.
  - **Ziele:**
    1. *Netlify* für den leichten Einstieg: eigenes Konto des Nutzers, dokumentierte
       Schnittstelle, Adresse mit HTTPS ohne eigene Domain.
    2. *Eigener Webspace oder Server* über SFTP, damit niemand an einen Anbieter gebunden ist.
       Vorhandene fremde Dateien werden nur nach einer zweiten Bestätigung ersetzt, gelöscht
       werden nur selbst hochgeladene Dateien.
    3. *Ordner* mit den fertigen Dateien für jeden anderen Weg.
  - **Ehrlich bei Grenzen:** Veröffentlicht werden Seiten, die vollständig im Browser laufen.
    Braucht ein Produkt einen eigenen Server, sagt DEVwerft das und bietet an, es umzubauen.
    Bausteine mit Anmeldung gehen als Paket für den eigenen Server hinaus (ADR-0064).
    Neue Produkte werden bevorzugt so geplant, dass sie ohne Server auskommen.
  - **Zurück und offline:** Jede frühere Fassung lässt sich über denselben Weg wieder online
    stellen. „Offline nehmen“ schaltet die Seite bei Netlify ab oder löscht auf dem Webspace die
    hochgeladenen Dateien.
  - **Zugangsdaten** liegen im Schlüsselbund. Der Schlüssel des SFTP-Servers wird beim ersten
    Verbinden gemerkt; ändert er sich, bricht die Verbindung vor der Anmeldung ab.
- **Verworfen:**
  - *Vercel:* Das kostenlose Angebot ist laut den Nutzungsbedingungen nur für persönliche oder
    nicht kommerzielle Zwecke erlaubt. Das wissen Einsteiger beim Klick nicht.
  - *Cloudflare:* möglich, der Ablauf braucht aber mehr Rechte und Schritte beim Anlegen des
    Zugangs. Kann später als weiteres Ziel hinter dem Trait `Host` dazukommen.
  - *GitHub Pages:* setzt ein öffentliches Repository oder ein bezahltes Konto voraus.
  - *Kommandozeilenprogramme der Anbieter:* müssten installiert und angemeldet werden.
- **Grenzen:** Das kostenlose Netlify-Angebot rechnet in Guthaben (Stand 12/2026: 300 im Monat,
  15 je Veröffentlichung). Der Zugang wird als persönlicher Schlüssel eingetragen. Eine Anmeldung
  per Klick bräuchte eine bei Netlify registrierte App von DEVwerft. SFTP meldet sich mit Passwort
  an, nicht mit Schlüsseldatei.
- **Folgen:** Der Stand aller Veröffentlichungen liegt lokal in `publications.json` im
  App-Datenordner.
