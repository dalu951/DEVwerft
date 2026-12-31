# ADR-0109: Produkte aufs eigene Handy holen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0044; Produkte mit eigener Datenbank regelt ADR-0133
- **Kontext:** „Mein Produkt“ zeigt nur ein Bild davon, wie es am Handy aussieht. In der Hand hielt man es
  erst nach dem Veröffentlichen, und auch dann nur als Seite im Browser, ohne Symbol und Namen.
- **Entscheidung:**
  - **Kurz im Heimnetz (`devwerft_core::share`):** „Code fürs Handy zeigen“ öffnet das Produkt für
    30 Minuten und zeigt einen QR-Code. Es öffnet sich nie von selbst und endet mit der Zeit, mit
    „Beenden“ oder mit der App. Nach dem Ruhezustand zählt auch die Uhrzeit, nicht nur die Laufzeit.
  - **Dieselben Dateien wie beim Veröffentlichen:** Ausgeliefert wird das Ergebnis von `publish::prepare`:
    aus einem gesicherten Stand gebaut, auf Zugangsdaten geprüft, nur lesend und nur die Dateien der Seite.
    Quelltext, `.env` und offene Änderungen sind so nicht erreichbar.
  - **Nur mit Code:** Die Adresse trägt 128 zufällige Bit. Der erste Aufruf tauscht sie gegen ein
    `HttpOnly`-Cookie und leitet auf `/` um, damit absolute Pfade stimmen und der Code nicht als Herkunft an
    Dritte geht. Ohne Cookie gibt es nur einen Hinweis. Andere Namen im `Host` werden abgewiesen, sonst
    könnte eine fremde Webseite über ihren eigenen Namen mitlesen (DNS-Rebinding).
  - **Nur im eigenen Netz:** Gelauscht wird an genau einer privaten IPv4-Adresse, nie an allen. Virtuelle
    Netze und VPNs bietet DEVwerft nicht an. Bei mehreren Netzen wählt der Mensch.
  - **Name und Symbol (`publish::homescreen`):** Beim Vorbereiten bekommt die Kopie, nie das Projekt, ein
    Web-App-Manifest, ein `apple-touch-icon` und ein Symbol: der erste Buchstabe des Titels auf der
    Hauptfarbe des Designs. Ein eigenes Manifest bleibt unberührt, ein eigenes quadratisches PNG ab
    180 Pixeln geht vor. Das gilt auch für das Paket für den eigenen Server. Alle Verweise sind relativ,
    damit auch ein Unterordner auf dem Webspace funktioniert.
  - **Der Browser urteilt:** Ein Test fragt Chromium über `Page.getInstallabilityErrors`, ob sich die Seite
    installieren lässt. Einen Service Worker verlangt Chromium dafür nicht.
- **Verworfen:**
  - *Den Startbefehl des Produkts ins Netz stellen:* Entwicklungsserver liefern oft auch Quelltext aus und
    sind nicht für fremde Geräte gedacht.
  - *Produkte mit eigener Datenbank öffnen:* Der Baustein „Daten“ kennt keine Anmeldung (ADR-0064), jeder im
    Netz käme an die Einträge. Beim Baustein „Anmeldung“ gingen Passwörter unverschlüsselt durchs WLAN.
  - *HTTPS im Heimnetz:* Ein selbst ausgestelltes Zertifikat führt am Handy zu einer Warnseite, die
    Einsteiger abschreckt und das Wegklicken übt.
  - *Tunnel über einen Anbieter:* Das Produkt wäre im Internet, ohne dass es jemand veröffentlicht hat.
  - *Manifest vom Agenten schreiben lassen:* kostet Verbrauch und gelingt nicht immer gleich.
- **Grenzen:** Die Verbindung im Heimnetz ist unverschlüsselt. Wer dort mitliest, sieht die Seite. Ohne HTTPS
  sperren Browser Kamera, Standort und die Installation. Eingaben am Handy gelten nur für diesen Code, weil
  jede Freigabe einen neuen Anschluss bekommt. Ob ein Netz wirklich das eigene Zuhause ist, erkennt DEVwerft
  nicht. Firewalls und Gast-WLANs können den Zugriff verhindern. Offline arbeiten veröffentlichte Produkte
  nicht (überholt durch ADR-0119). Ein Symbol nur als SVG wird nicht übernommen, weil iPhones ein PNG brauchen.
- **Folgen:** Vorbereitete Seiten haben bis zu drei Dateien mehr. Bereits Veröffentlichtes bekommt Name und
  Symbol mit der nächsten Fassung, `Publication::app` hält das fest. Neu sind `ab_glyph` (zeichnet den
  Buchstaben), `netdev` und `getrandom` (beide schon über iroh dabei) und 19 KB der Schrift Inter (OFL).
