# ADR-0151: Eine Fassung erst als Entwurf zeigen, dann genau sie übernehmen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0044, ADR-0119 und ADR-0136
- **Kontext:** Ein Produkt war „online“ oder „nicht online“. Wer eine neue Fassung erst der Familie zeigen wollte, musste
  sie für alle veröffentlichen.
- **Optionen:** ein zweites Ziel je Projekt (doppelte Einrichtung) · eine zweite Seite bei Netlify (weiterer Name, bleibt
  leicht liegen) · den Entwurf beim Anbieter umschalten oder umbenennen (geht nur bei Netlify, und die Seite trüge dann
  die Angaben des Entwurfs) · beim Übernehmen neu bauen (kann etwas anderes ergeben als das Gezeigte) · eigene Adresse
  beim selben Ziel, Dateien auf dem Rechner aufheben
- **Entscheidung:**
  - **Eigene Adresse beim selben Ziel.** Netlify: `draft: true`, die Seite für alle bleibt, und ein Entwurf kostet kein
    Guthaben für eine Veröffentlichung. Webspace: Unterordner `entwurf-` mit 128 Bit Zufall. Je Projekt gibt es
    höchstens einen Entwurf, ein neuer löscht den vorigen und bekommt einen neuen Link.
  - **Übernommen werden die gezeigten Dateien, kein neuer Bau.** `DraftShelf` hebt sie samt Prüfsummen im Datenordner
    der App auf, auch über einen Neustart. „So übernehmen“ legt sie als vorbereiteten Stand bereit. Danach gilt der
    gewohnte Weg: Okay im Fenster, Übertragen, Nachsehen, notfalls zurück (ADR-0136). Fehlt eine Datei oder ist sie
    verändert, geht nichts online.
  - **Der Entwurf weicht in zwei Punkten ab:** Jede Seite bittet Suchmaschinen, sie nicht aufzunehmen (`noindex`), und der
    Vorrat für unterwegs (ADR-0119) bleibt draußen. Sonst ließe sich ein verworfener Entwurf ohne Internet noch öffnen.
    Beides steht nur in einer Kopie und geht nie mit online. In `robots.txt` steht nichts, das verriete den Ordner.
  - **Dieselben Hürden wie für alle:** Zugangsdaten halten auf, offene Daten brauchen ein eigenes Ja (ADR-0053). Ein Link
    ist kein Schutz, das steht vor dem Zeigen und auf der Karte.
  - **Verworfen heißt weg.** DEVwerft löscht beim Anbieter und sieht unter dem Link nach. Solange er noch etwas zeigt,
    bleibt der Entwurf in der Liste. Eingetragen wird er, bevor die erste Datei dort liegt, damit auch nach einem Abbruch
    nichts Unbekanntes liegen bleibt. Offline nehmen löscht ihn mit, ein anderes Ziel geht erst ohne Entwurf.
  - **Auf dem Webspace nur mit relativen Adressen.** Lädt eine Seite `/app.js`, träfe sie im Unterordner auf die Fassung
    für alle. Das wird vorher erkannt, und die Änderung lässt sich als Wunsch abgeben. Umgeschrieben wird nichts, sonst
    wäre das Gezeigte nicht das Übernommene.
  - **Gleiche Einträge werden genannt.** Auf dem Webspace teilen sich Entwurf und Seite den Speicher des Browsers, mit
    einer Datenbank im Netz sogar alles. Die Karte sagt das.
- **Grenzen:** `noindex` ist eine Bitte. Zeigt ein Webspace Ordnerlisten an und fehlt dort eine Startseite, ist der Name
  des Entwurfs zu sehen. Verweise auf die Hauptadresse, die erst ein Skript zusammensetzt, fallen höchstens beim Nachsehen
  auf. Bringt ein Produkt einen eigenen Service Worker mit, kann ein Besucher einen verworfenen Entwurf in seinem Browser
  behalten. Netlify löscht Entwürfe nach 30 Tagen selbst, übernehmen lassen sie sich trotzdem. Bei Netlify gibt es keinen
  Entwurf, solange die Seite offline ist: Sie dafür einzuschalten brächte die alte Fassung zurück. Produkte mit eigenem
  Server gehen als Paket hinaus und haben keinen Entwurf. Geprüft gegen einen nachgebauten Webspace und ein nachgebautes
  Netlify, nicht gegen echte Anbieter.
- **Folgen:** Neue Ziele brauchen `Host::show` und `Host::withdraw`. Die aufgehobenen Dateien belegen Platz, bis der Entwurf
  übernommen oder verworfen ist.
- **Quellen (31.12.2026):** [Netlify API, Draft deploys](https://docs.netlify.com/api-and-cli-guides/api-guides/get-started-with-api.md) ·
  [Löschen von Deploys](https://docs.netlify.com/deploy/manage-deploys/manage-deploys-overview.md) ·
  [Guthaben](https://docs.netlify.com/manage/billing/billing-for-credit-based-plans/how-credits-work.md)
