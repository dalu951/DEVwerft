# ADR-0052: Neue Pakete prüfen und eine Wartefrist einhalten

- **Status:** angenommen
- **Datum:** 2026-12-23

## Kontext

Die Repo-Pflege holte mit `cargo update`, `npm update`, `pnpm update` und `go get -u` immer das
Allerneueste. Untergeschobene Versionen fallen meist nach Stunden oder wenigen Tagen auf, wer
sofort aktualisiert, bekommt sie trotzdem. Dazu denken sich Modelle Paketnamen aus. Solche Namen
melden Angreifer selbst an. DEVwerft führte Tests und Builds aus, ohne neue Pakete anzusehen.

Die Paketwerkzeuge bringen eigene Fristen mit, aber jedes anders und nicht jede Version. Cargo und
Go kennen in den verbreiteten Fassungen keine. Ausnahmen für Sicherheitskorrekturen macht keines
von selbst.

## Entscheidung

- **DEVwerft prüft selbst (`care::packages`).** Der `Inspector` fragt das öffentliche Verzeichnis
  des Ökosystems (crates.io, npm, PyPI, Go-Proxy, Packagist, RubyGems) nach Existenz und
  Erscheinungstag und OSV nach Schadmeldungen (`MAL-…`). Die Fristen der Werkzeuge nutzt er nur
  als Abkürzung. Es zählt, was danach in der Sperrdatei steht.
- **Drei Tage als Vorgabe,** einstellbar von keiner Frist bis 90 Tage, gemeinsam für alle
  Projekte. Schadsoftware und erfundene Namen werden auch ohne Frist angehalten.
- **Sicherheitskorrekturen warten nicht.** Ausgenommen ist genau die kleinste Version, die eine
  Lücke im bisherigen Stand schließt, samt Paketen, die unter derselben Nummer dazugehören. Gibt
  es schon eine reife Version ohne die Lücke, gilt die Ausnahme nicht. Wer eine Lücke meldet,
  kann so nicht jede beliebige neue Version durchbringen.
- **Pflege in Schritten mit Rückweg.** Jeder Schritt ändert nur Manifest und Sperrdatei, wird
  geprüft und sonst zurückgenommen. Geht nicht alles zusammen, kommt Paket für Paket. Was schon
  im Projekt steht, wird nie älter gemacht. Installationsskripte bleiben aus.
- **Schranke vor jeder Prüfung (`PackageGate`).** Sie merkt sich die Pakete vor der Arbeit des
  Agenten und prüft, was dazukommt, bevor DEVwerft Tests oder Builds startet. Der Agent bekommt
  den Grund und eine reife Version genannt und bessert nach. Das gilt im geführten Ablauf, in
  „Mein Produkt“ und bei der CI-Reparatur.
- **Im Zweifel anhalten.** Ist ein Verzeichnis nicht erreichbar, bleibt die Pflege beim alten
  Stand, und der Ablauf hält mit einer Meldung an. „Mein Produkt“ wartet und versucht es wieder.
- **Dependabot und Renovate** bekommen dieselbe Vorgabe von drei Tagen in ihre Konfiguration.

## Konsequenzen

- Die Namen neuer Pakete gehen an die öffentlichen Verzeichnisse und an OSV, wie bei jeder
  Installation. Sonst geht nichts hinaus.
- Freie Sitzungen und das Terminal haben keine Schranke. Auch in Abläufen kann ein Agent in
  seiner Sandbox selbst installieren, bevor DEVwerft prüft. Dagegen hilft nur die Abschottung
  (ADR-0043).
- Pakete aus Git, von Adressen und aus Ordnern werden nicht geprüft. Nutzt ein Projekt ein eigenes
  Verzeichnis, gelten dort unbekannte Pakete als in Ordnung.
- Geprüft wird die Herkunft, nicht der Inhalt. Eine untergeschobene Version, die länger als die
  Frist unentdeckt bleibt, kommt durch.
- Bei Go aktualisiert die Pflege nur Module, die das Projekt selbst nennt.
- Module mit eigenem Installationsskript muss man nach der Pflege eventuell mit `npm rebuild`
  fertigstellen.
