# ADR-0158: Vorschau beim Teilen und Verweise ins Leere

- **Status:** angenommen (2026-12-31), ergänzt ADR-0044, ADR-0109, ADR-0119 und ADR-0151
- **Kontext:** Wer den Link zu seinem Produkt verschickte, sah in WhatsApp oder Signal oft nur die nackte Adresse. Ein
  Verweis auf ein Impressum, das es nicht gibt, fiel erst Besuchern auf.
- **Optionen:** den Agenten die Angaben ins Projekt schreiben lassen (kostet einen Lauf, und jedes neue Produkt braucht
  es wieder) · ein Dienst für Vorschaubilder (Daten an Dritte) · ein gemaltes Bild mit dem Titel (sagt wenig) · in der
  vorbereiteten Kopie ergänzen, mit einem Bild der echten Startseite
- **Entscheidung:**
  - **Eigene Angaben gewinnen, jede für sich.** Ergänzt werden nur `description`, `og:title`, `og:description`,
    `og:type`, `og:image`, `og:url` und `twitter:card`, die fehlen, und nur in der Kopie. Das Projekt bleibt unberührt.
  - **Erfunden wird nichts.** Die Beschreibung kommt aus der Seite oder dem Satz direkt unter der Hauptüberschrift. Hat
    der eine Kennung oder Rolle, füllt ihn meist ein Skript, dann zählt er nicht. Sonst steht ein Hinweis im Fenster.
  - **Das Bild zeigt die Startseite ohne Einträge.** Der Browser startet mit leerem Profil und erreicht nur die
    vorbereiteten Dateien (`Browser::start_apart`): kein Netz und keinen anderen Dienst auf dem Rechner, sonst könnten
    Einträge aus einer laufenden Datenbank ins Bild geraten. 1200 × 630 Pixel, höchstens 500 KB, weil WhatsApp ab
    600 KB keines zeigt. Ohne Browser oder bei leerer Seite dient das Symbol aus ADR-0109.
  - **Die Adresse kommt zuletzt hinein.** Ein Bild wird nur mit vollständiger Adresse gefunden. `Host::address` legt sie
    vor dem Übertragen fest, bei Netlify entsteht dafür die Seite. `Site::finished` trägt sie ein und rechnet den Vorrat
    für unterwegs neu, denn er kennt die Prüfsummen der Seiten.
  - **Verweise ins Leere werden genannt, aufgehalten wird nichts.** Geprüft werden eigene Seiten und Dateien in allen
    HTML-Seiten, Groß- und Kleinschreibung zählt wie auf dem Server. In der Startseite, wie sie nach dem Laden im
    Browser steht, zählen nur Dateien mit Endung, alles andere kann ein Skript beantworten. Was Netlify selbst findet
    (`/ueber` für `ueber.html`, `_redirects`), gilt dort als gefunden. Beheben lässt es sich mit einem Wunsch.
  - **Dazu zwei Hinweise:** fehlende Sprache der Startseite und, nur bei Netlify, eine fehlende `404.html`. Auf dem
    Webspace bestimmt der Anbieter, was dann erscheint.
  - **Auf Wunsch nicht in Suchmaschinen.** Jede Seite bekommt `noindex`. Die Wahl bleibt gemerkt und gilt auch für
    zurückgeholte Fassungen. In `robots.txt` steht nichts: Wer das Lesen verbietet, verhindert, dass die Bitte ankommt.
- **Grenzen:** Entwürfe und Ordner zum Selbst-Hochladen haben kein Bild, denn ihre endgültige Adresse ist offen.
  Unterseiten bekommen keine eigene Vorschau. Produkte mit eigenem Server bekommen Titel und Beschreibung. Sprungmarken,
  Adressen in CSS und fremde Seiten werden nicht geprüft, ebenso wenig Seiten, deren Adresse ohne Endung erst ein Skript
  einfügt. Sperrt eine eigene `robots.txt`, wirkt `noindex` nicht. Messenger merken sich alte Vorschauen. Geprüft
  gegen ein nachgebautes Netlify und einen nachgebauten Webspace, nicht gegen echte Anbieter oder Messenger.
- **Folgen:** Veröffentlicht werden die geprüften Dateien plus Adresse, Bildangabe und auf Wunsch `noindex`. Neue Ziele, die
  ihre Adresse erst beim Anlegen erfahren, brauchen `Host::address`. Wer Seiten nach `offline::add` noch ändert, muss
  `offline::restock` aufrufen.
- **Quellen (31.12.2026):** [WhatsApp, Link-Vorschau](https://developers.facebook.com/documentation/business-messaging/whatsapp/link-previews/) ·
  [Netlify, eigene 404-Seite](https://docs.netlify.com/manage/routing/redirects/redirect-options/) ·
  [Google, noindex](https://developers.google.com/search/docs/advanced/crawling/block-indexing)
