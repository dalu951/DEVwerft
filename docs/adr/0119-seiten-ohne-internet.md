# ADR-0119: Veröffentlichte Seiten öffnen sich auch ohne Internet

- **Status:** angenommen (2026-12-31), ergänzt ADR-0044 und ADR-0109
- **Kontext:** Veröffentlichte Produkte haben Name und Symbol und liegen wie eine App auf dem Handy. Ohne
  Netz blieb der Bildschirm trotzdem leer, obwohl die Seiten ganz im Browser laufen.
- **Entscheidung:**
  - **Ein Service Worker in der vorbereiteten Kopie (`publish::offline`):** `publish::prepare` ergänzt
    `app-offline.js` und einen Verweis darauf in `index.html`, nie im Projekt. Dieselbe Datei meldet sich auf
    der Seite an und läuft danach als Service Worker. Sie enthält die Liste der Dateien mit Prüfsummen, daher
    ist sie genau dann neu, wenn sich die Seite geändert hat.
  - **Zuerst das Netz, dann der Vorrat:** Mit Internet kommt alles von dort und wird beim Server nachgefragt,
    auch wenn der Browser es noch im Zwischenspeicher hat. Eine neue Fassung erscheint so beim nächsten Öffnen
    und trifft nie auf alte Skripte. Ohne Netz oder nach drei Sekunden ohne Antwort kommt die Seite samt
    ihren Bausteinen aus dem Vorrat.
  - **Vorrat je Prüfsumme:** Eine neue Fassung lädt nur, was sich geändert hat. Alte Dateien verschwinden
    erst, wenn die neue vollständig da ist.
  - **Räumt sich selbst weg:** Nach jedem Öffnen mit Netz fragt der Service Worker nach seiner eigenen Datei.
    Gibt es sie nicht mehr (401, 403, 404, 410 oder eine HTML-Seite an ihrer Stelle), löscht er Vorrat und
    Anmeldung. Browser tun das bei einer fehlenden Datei nicht von selbst. So wirkt „Offline nehmen“ bei allen
    Zielen, ohne dass etwas auf dem Server liegen bleibt.
  - **Eigenes geht vor:** Bringt das Produkt einen Service Worker mit, ergänzt DEVwerft nichts.
  - **Zuletzt übertragen:** Auf dem Webspace kommt `app-offline.js` nach der Startseite, sonst legten Besucher
    während der Übertragung eine halb alte Fassung zurück.
  - **Ehrlich vorher:** Die Bestätigung sagt „auch ohne Internet“ nur, wenn alles in den Vorrat passt (20 MB,
    1000 Dateien) und nichts Erkennbares von fremden Adressen kommt. Sonst steht dort „nur teilweise“.
- **Verworfen:**
  - *Zuerst der Vorrat:* wäre schneller, zeigt nach dem Veröffentlichen aber einmal die alte Fassung. Das
    sieht für Einsteiger wie ein Fehler aus.
  - *Workbox oder ein PWA-Plugin:* müsste in jedes Produkt und jeden Baukasten eingebaut werden, Seiten ohne
    Bauschritt haben keinen.
  - *Beim Offline-Nehmen einen Service Worker zurücklassen, der sich löscht:* Netlify liefert von einer
    abgeschalteten Seite nichts mehr aus, und auf dem Webspace bliebe eine Datei liegen.
  - *Fremde Bausteine mit ablegen:* Antworten anderer Server sind oft nicht lesbar und ändern sich ungefragt.
- **Grenzen:** Nur mit `https://`. Der erste Besuch muss über die Startseite gehen. Produkte mit eigenem Server
  bleiben außen vor. Unbekannte Adressen führen ohne Netz zur Startseite. Safari löscht den Speicher von
  Seiten, die lange niemand öffnet. Wer nach dem Offline-Nehmen nie wieder mit Netz kommt, behält die Seite.
  Fremde Adressen, die erst im Skript zusammengesetzt werden, erkennt DEVwerft nicht. Geprüft ist es in
  Chromium, nicht mit Safari, einem echten Telefon oder dem echten Netlify. Womit Netlify bei abgeschalteten
  Seiten antwortet, ist nicht dokumentiert.
- **Folgen:** Vorbereitete Seiten haben eine Datei mehr. Jedes Öffnen kostet eine kleine Anfrage zusätzlich.
  Bereits Veröffentlichtes bekommt es mit der nächsten Fassung, `Publication::offline` hält das fest.
