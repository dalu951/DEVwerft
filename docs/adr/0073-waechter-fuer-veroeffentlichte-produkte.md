# ADR-0073: Wächter für veröffentlichte Produkte

- **Status:** angenommen (2026-12-23), ergänzt ADR-0044, ADR-0062 und ADR-0064
- **Kontext:** Nach dem Veröffentlichen sah DEVwerft nicht mehr hin. Fiel die Seite aus, lief ein
  Zertifikat ab oder stürzte eine Funktion ab, merkten es zuerst die Besucher. Einen eigenen Server,
  der rund um die Uhr nachsieht, betreibt das Projekt nicht.
- **Entscheidung (`devwerft_core::uptime`):**
  - **Der Rechner des Nutzers sieht nach,** solange DEVwerft läuft: die Startseite alle 15 Minuten,
    das Zertifikat alle 6 Stunden. Das steht so in der Oberfläche. Beobachtet wird, was über
    DEVwerft online ist. Bei Paketen für den eigenen Server trägt der Mensch die Adresse ein.
  - **Lieber später als falsch:** Ohne Netz zählt keine Prüfung. Ein Ausfall gilt erst nach der
    zweiten Störung im Abstand von zwei Minuten, ohne jede Antwort nach der dritten.
  - **Auch fremder Inhalt ist ein Ausfall:** DEVwerft merkt sich beim Veröffentlichen den Titel der
    Seite. Eine geparkte Domain antwortet sonst mit „alles in Ordnung“.
  - **Zertifikate nach ihrer Laufzeit:** Gewarnt wird, wenn weniger als ein Fünftel der Laufzeit
    übrig ist, höchstens 14 Tage vorher. Let's Encrypt verkürzt die Laufzeit 2027 auf 64 und später
    auf 45 Tage. Eine feste Grenze von 30 Tagen würde dann ständig Fehlalarm geben. Zum Lesen des
    Zertifikats baut DEVwerft eine eigene Verbindung auf, die nichts sendet und deshalb auch
    ungültige annehmen darf. Ob es gilt, entscheidet allein der normale Abruf.
  - **Domain nur auf Wunsch:** Das Ablaufdatum kennt die Vergabestelle (RDAP, gefunden über das
    Verzeichnis der IANA). Sie ist ein Dritter und erfährt den Namen, deshalb ist die Abfrage ab
    Werk aus. Viele Länderendungen wie `.de` nennen kein Datum. Das sagt DEVwerft offen.
  - **Fehler im Betrieb bleiben beim Produkt:** Der Baustein „Anmeldung“ zählt unerwartete Fehler in
    seiner eigenen Datenbank: Art, Stelle im Quelltext, Adressmuster, Anzahl und Zeit. Meldungstexte,
    Eingaben und Konten speichert er nicht. Höchstens 50 Arten, höchstens 30 Tage. Die App holt sie
    stündlich ab. Eine neue Fassung beginnt mit leerer Liste, so verschwindet Repariertes von selbst.
  - **Schlüssel ohne Geheimnis im Paket:** DEVwerft erzeugt einen Schlüssel und legt ihn in den
    Schlüsselbund. Im Paket steht nur seine Prüfsumme (`devwerft.json`). Ohne passenden Schlüssel
    antwortet das Produkt, als gäbe es die Adresse nicht. Der Schlüssel geht nur über https hinaus.
  - **Antworten sind fremde Texte (ADR-0046):** Von den Fehlern bleibt nur, was einem festen Muster
    entspricht und im Projekt wirklich vorkommt. Freitext erreicht den Agenten nie.
  - **Meldung im Posteingang** als neue Art „Im Betrieb“, ohne eigenes Mitteilungssystem. Jede
    Störung verschwindet, sobald die Ursache weg ist.
  - **Reparatur bleibt beim Menschen:** erneut online stellen (mit demselben Okay wie immer), ein
    Wunsch an „Mein Produkt“ bei Fehlern, sonst eine Anleitung. Von selbst ändert der Wächter nichts.
- **Verworfen:**
  - *Ein Überwachungsdienst im Netz:* bräuchte ein Konto oder einen Server des Projekts.
  - *Gegenprobe über einen fremden Server,* ob der eigene Anschluss gestört ist: verriete Dritten
    Zeitpunkte. Stattdessen braucht es mehrere Fehlversuche.
  - *Fehler aus dem Browser der Besucher sammeln:* bräuchte deren Einwilligung und eine offene
    Adresse, die jeder füllen könnte.
- **Grenzen:** Ist der Rechner aus, merkt DEVwerft nichts. Ein gestörter eigener Anschluss kann wie
  ein Ausfall aussehen. Hinter einem Proxy lässt sich das Ablaufdatum des Zertifikats nicht lesen.
  Geprüft wird die Startseite, nicht jede Funktion. Produkte, die vor dieser Fassung veröffentlicht
  wurden, haben noch keinen gemerkten Titel. Fehler meldet nur der Baustein „Anmeldung“, und nur aus
  einem Paket, das DEVwerft angelegt hat.
- **Quellen:** [Let's Encrypt: 64 Tage](https://letsencrypt.org/2026/10/07/64-day-certs.html),
  [Let's Encrypt: von 90 auf 45 Tage](https://letsencrypt.org/2025/12/02/from-90-to-45.html),
  [IANA: RDAP-Verzeichnis](https://data.iana.org/rdap/dns.json)
