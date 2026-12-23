# ADR-0053: Fremdenblick vor dem Veröffentlichen

- **Status:** angenommen (2026-12-23), ergänzt ADR-0044, ergänzt durch ADR-0064
- **Kontext:** Seiten, die ganz im Browser laufen, sprechen oft direkt mit einer Datenbank im Netz.
  Der Schlüssel dafür steht in der Seite, jeder Besucher hat ihn. Allein die Zeilenrechte der
  Datenbank entscheiden, wer was sieht. Fehlen sie, funktioniert alles, und niemand merkt etwas.
  Bisher stand Sicherheit nur als Satz im Auftrag an den Agenten.
- **Entscheidung (`devwerft_core::stranger`):**
  - **Erst lesen:** Beim Vorbereiten liest DEVwerft im selben Commit die SQL-Dateien und rechnet
    aus, was nach allen Änderungen gilt: Zeilenrechte, Regeln, entzogene Rechte, Sichten (sie
    umgehen die Zeilenrechte ohne `security_invoker`) und Regeln der Dateiablage. „Jeder
    Angemeldete sieht alles“ zählt als Fund, denn ein Konto kann sich jeder anlegen.
  - **Dann nachsehen:** Was auf dem eigenen Rechner läuft, wird als Unbekannter und mit einem
    frischen Testkonto abgefragt. Einträge des Testkontos selbst zählen nicht. Beim eigenen Server
    kommen die Adressen aus dem Quelltext; abgefragt wird nur mit GET, und Namen wie `logout` oder
    `delete` bleiben aus.
  - **Im Netz nur auf Klick:** Eine Datenbank im Netz fragt DEVwerft erst, wenn der Mensch sagt,
    dass es seine ist. Nur lesend und ohne Konto, mit dem Schlüssel, den die Seite jedem gibt.
  - **Ungeklärt ist nicht sicher:** Offenes und Ungeklärtes verlangen ein eigenes Ja. Das prüft der
    Befehl, nicht nur der Knopf, auch beim Ablegen in einen Ordner. Nach jedem neuen Nachsehen gilt
    ein früheres Ja nicht mehr.
  - **Keine Inhalte:** Behalten werden nur Namen von Tabellen, Adressen und Feldern.
  - **Generalschlüssel:** Ein `service_role`- oder `sb_secret_`-Schlüssel umgeht alle Regeln und
    verhindert die Veröffentlichung wie jedes andere Geheimnis.
  - **Reparatur:** Funde gehen als Wunsch an „Mein Produkt“, mit demselben Weg über Tests und
    Prüfung. Die Bauregeln verlangen Zeilenrechte jetzt von Anfang an.
- **Verworfen:**
  - *Schreibversuche als Fremder:* könnten echte Daten verändern. Ändern und Löschen beurteilt
    DEVwerft deshalb nur aus den Regeln.
  - *Den eigenen Server selbst starten:* braucht Zugangsdaten und Testdaten, die im Commit fehlen.
    Gefragt wird das Produkt, das der Mensch mit „Ansehen“ gestartet hat.
    Für Produkte aus einem Baustein gilt das seit ADR-0064 nicht mehr.
  - *Ein vollständiger SQL-Leser:* Der eigene kleine Leser wurde gegen Postgres 16 mit PostgREST
    abgeglichen. Unverstandenes gilt nicht als Schutz.
- **Grenzen:** Firebase, PocketBase, Appwrite, Convex und andere werden nur erkannt und als
  ungeklärt gemeldet. Öffentliche Ordner der Dateiablage, Datenbankfunktionen und andere Schemas
  als `public` prüft DEVwerft nicht. Dynamisches SQL (`execute format(…)`) bleibt unverstanden und
  führt eher zu einem Fund zu viel. Eine leere Antwort ohne Regel im Projekt bleibt ungeklärt.
  Seit 30.10.2026 gibt Supabase neue Tabellen erst nach einem `grant` heraus. DEVwerft verlässt
  sich darauf nicht und meldet fehlende Zeilenrechte trotzdem.
- **Folgen:** In der lokalen Datenbank und auf dem lokalen Server bleibt je Start der App höchstens
  ein Testkonto `fremdenblick-…@example.com` mit zufälligem Passwort zurück.
