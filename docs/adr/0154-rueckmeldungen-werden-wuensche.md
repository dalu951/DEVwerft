# ADR-0154: Rückmeldungen der Nutzer werden Wünsche

- **Status:** angenommen (2026-12-31), ergänzt ADR-0046, ADR-0064 und ADR-0073
- **Kontext:** Wer ein fertiges Produkt benutzt, merkt als Erster, was nicht klappt. Sagen konnte er es
  nur außerhalb des Produkts. Abstürze zählt der Baustein „Anmeldung“ schon (ADR-0073), ein Knopf, der
  nichts tut, stürzt aber nicht ab. Was Menschen schreiben, ist ein fremder Text und könnte Anweisungen
  an den Agenten enthalten.
- **Entscheidung:**
  - **Knopf „Etwas stimmt nicht“ im Baustein „Anmeldung“** (`server/reports.js`, `public/report.js`):
    ein Textfeld, dazu die Seite, auf der jemand gerade ist, ohne alles hinter `?`. Das Formular sagt
    vor dem Abschicken, wer die Meldung liest, was mitgeht und dass ein KI-Dienst den Text bekommen kann.
  - **Begrenzt:** Melden darf nur, wer angemeldet ist, höchstens 1000 Zeichen und fünfmal am Tag. Das
    Produkt behält höchstens 100 Meldungen und keine länger als 30 Tage.
  - **Ohne Konto:** Heraus gehen Text, Seite und Zeit. Das Konto bleibt in der Datenbank des Produkts,
    es zählt nur für die Grenze. Wird es gelöscht oder gesperrt, verschwinden seine Meldungen auch in
    DEVwerft, denn dort steht immer nur die letzte Liste des Produkts.
  - **Derselbe Abholweg wie bei Fehlern:** stündlich, mit dem Schlüssel aus dem Schlüsselbund, nur über
    https. In einem Produkt, das DEVwerft nicht verpackt hat, fehlt der Knopf, weil niemand mitliest.
  - **Gleiches zusammen, ohne Agent** (`uptime::topics`): Meldungen derselben Seite, die mindestens die
    Hälfte ihrer bezeichnenden Wörter teilen, stehen zusammen. Alle bleiben lesbar, eine falsche
    Zuordnung versteckt also nichts.
  - **Erst ein Klick macht daraus einen Auftrag:** „Mein Produkt“ zeigt die Meldungen in der Karte
    „Rückmeldungen“, der Posteingang nennt nur, dass es welche gibt. „Als Wunsch übernehmen“ legt sie
    in den Eingang für Wünsche, auf Wunsch mit eigenen Worten dazu. „Abhaken“ ändert nichts am Produkt.
  - **Fremd bleibt fremd (ADR-0046):** Beim Abholen entfernt `foreign::clean` alles Versteckte und
    zeigt es dem Menschen. Im Wunsch stehen die Meldungen eingezäunt hinter einer Naht, wie bei
    markierten Stellen (ADR-0071). Nur die Planung sieht sie, und die darf nur lesen. In Verlauf und
    Plan kommen allein die Worte des Menschen.
  - **Keine Störung:** Eine Meldung ändert den Zustand des Wächters nicht und löst keine Automation aus.
- **Verworfen:**
  - *Ein Agent fasst zusammen und schlägt vor:* kostet bei jeder Meldung und liest fremden Text, bevor
    ihn ein Mensch gesehen hat.
  - *Melden ohne Anmeldung:* Dann könnte jeder die Liste füllen.
  - *Bildschirmfoto mitschicken:* zeigt fremde Einträge.
- **Grenzen:** Nur neue Produkte mit Anmeldung auf dem eigenen Server haben den Knopf. Wer sich nicht
  anmelden kann, kann das auch nicht melden. Sichtbare Anweisungen in einer Meldung bleiben stehen, sie
  sind nur gekennzeichnet; davor steht der Mensch, der den Wunsch auslöst. In einen Wunsch gehen
  höchstens fünf Meldungen einer Gruppe. Wer meldet, erfährt nicht, was daraus wurde. Wer sehr viele
  Konten anlegen darf (`OPEN_SIGN_UP=yes`), kann ältere, noch nicht abgeholte Meldungen verdrängen.
