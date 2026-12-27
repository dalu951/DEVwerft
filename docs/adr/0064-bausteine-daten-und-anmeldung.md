# ADR-0064: Bausteine „Daten“ und „Anmeldung“ ohne Cloud-Konto

- **Status:** angenommen (2026-12-23), ergänzt ADR-0037, ADR-0039, ADR-0044 und ADR-0053;
  Gruppen, Einladungen und Links für neue Passwörter regelt ADR-0108
- **Kontext:** Viele Ideen brauchen gespeicherte Daten oder mehrere Nutzer. Bisher gab es dafür nur
  Speicher im Browser oder einen Dienst mit Konto im Netz. Baut ein Agent die Anmeldung jedes Mal
  neu, fehlt schnell eine Prüfung, und niemand merkt es. Der Fremdenblick musste dabei oft
  „kann nicht nachsehen“ melden.
- **Entscheidung:**
  - **Zwei Vorlagen, eine Grundlage (`project::blocks`):** „Web-App mit Daten“ und „Web-App mit
    Anmeldung“. Beide laufen mit Node.js ab 22.13 und dem eingebauten `node:sqlite`, ohne ein
    einziges Paket und ohne Bauschritt. So starten sie ohne Internet, und es gibt keine fremden
    Pakete zu pflegen. Die Dateien liegen lesbar unter `project/starters/` und bringen Tests mit.
  - **Migrationen:** nummerierte SQL-Dateien mit Prüfsumme, jede in einer eigenen Transaktion. Vor
    jeder Änderung an einer vorhandenen Datenbank entsteht eine Kopie in `data/backups/`.
  - **„Daten“ bleibt auf dem Rechner:** Ohne Anmeldung wäre im Netz alles offen. Der Server bindet
    nur an `127.0.0.1`, lehnt fremde Namen im `Host`-Kopf ab (sonst käme eine fremde Webseite über
    DNS-Rebinding heran) und startet nicht, wenn er ins Netz gestellt werden soll.
  - **„Anmeldung“ ist überall Pflicht:** Jede Adresse verlangt ein Konto, außer sie ist
    ausdrücklich als offen markiert. Jede Abfrage nennt den Besitzer, Fremdes ist „nicht gefunden“.
    Passwörter mit scrypt (N=2^15, r=8, p=3, eine der von OWASP genannten Einstellungen), Sitzungen
    nur als Prüfsumme gespeichert, Cookie `HttpOnly`, Bremse gegen Durchprobieren. Öffentlich nur
    mit `PUBLIC_URL=https://…`, dann zusätzlich `Secure` und HSTS.
  - **Der Fremdenblick probiert Bausteine selbst aus (`stranger::trial`):** ADR-0053 hatte das für
    beliebige Server verworfen, weil Zugangs- und Testdaten fehlen. Ein Baustein braucht beides
    nicht. DEVwerft startet ihn abgeschottet (ADR-0043) aus einer Wegwerfkopie mit leerer Datenbank,
    legt zwei Testkonten an und in jede Tabelle einen Eintrag des ersten. Dann versuchen ein
    Fremder und das zweite Konto, ihn über jede Adresse zu lesen, zu ändern und zu löschen. Echte
    Daten sind nie beteiligt, deshalb sind hier auch Schreibversuche erlaubt. Eine Tabelle, an die
    keine Adresse führt, gilt als ungeklärt. Startet das Produkt nicht, bleibt der bisherige Weg.
  - **„Mein Produkt“ wählt mit:** Das Produktbild nennt, wo die Daten liegen (`storage`): Browser,
    Datenbank oder Konten. Im Zweifel bleibt es beim Browser. Der passende Baustein wird vor der
    Planung eingebaut, wenn Node.js reicht und das Projekt noch leer ist. Vor „fertig“ läuft die
    Probe mit den zwei Konten; kommt ein Fremder an Daten, geht es zurück an den Agenten.
  - **Veröffentlichen als Paket:** Netlify und Webspace führen keinen Server aus. Produkte mit
    Anmeldung gibt es als Ordner für einen eigenen Server: `Dockerfile` und `compose.yaml` mit
    Caddy, das https von allein einrichtet. Produkte ohne Anmeldung gehen nicht hinaus, DEVwerft
    bietet stattdessen an, die Anmeldung einzubauen.
- **Verworfen:**
  - *PocketBase:* noch vor Version 1.0 und ein weiteres Programm, das man laden und pflegen muss.
  - *Supabase oder ein anderer Dienst:* braucht ein Konto und Internet.
  - *SQLite als npm-Paket:* bringt vorkompilierte Dateien oder einen Bauschritt mit und startet
    nicht ohne Internet.
  - *Hoster mit Server per Klick:* Dauerhafte Datenträger, Kosten und Zugänge unterscheiden sich
    stark. Kann später als Ziel hinter dem Trait `Host` dazukommen.
- **Grenzen:** `node:sqlite` ist laut Dokumentation noch als Vorabfassung („Release candidate“)
  gekennzeichnet, in Node.js 22 als experimentell. E-Mails verschicken die Bausteine nicht; ein
  vergessenes Passwort ersetzt, wer den Server betreibt. Teilen sich Menschen Einträge mit Absicht,
  meldet die Probe das trotzdem. Adressen, die sie nicht im Quelltext erkennt, prüft sie nicht. Sie
  ist keine Garantie.
- **Quellen:** [Node.js: SQLite](https://nodejs.org/api/sqlite.html),
  [OWASP: Password Storage Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Password_Storage_Cheat_Sheet.html)
