# ADR-0096: Versionierte Dateien immer lesen

- **Status:** angenommen (2026-12-24), ergänzt ADR-0047, ADR-0051 und ADR-0084
- **Kontext:** Mehrere Suchen gingen die Ordner eines Projekts nach den Regeln aus `.gitignore` durch.
  Diese Regeln gelten aber nur für Dateien, die Git noch nicht kennt. Liegt eine Sperrdatei in einem
  ausgeschlossenen Ordner und wurde trotzdem aufgenommen, las der Sicherheits-Scan sie nicht und meldete
  „Keine bekannten Probleme“. DEVwerft selbst war betroffen: Die Gradle-Dateien der Handy-App liegen
  unter `mobile/src-tauri/gen/` und fehlten im Scan und in der Stückliste, ohne jeden Hinweis.
  Dasselbe galt für Ordner, die nach ihrem Namen übergangen werden (`build`, `dist`, `vendor`), und für
  Punktordner wie `.github/actions`.
- **Optionen:** nur noch `git ls-files` lesen (übersieht neue Dateien und Projekte ohne Git) · die
  Regeln aus `.gitignore` nicht mehr beachten (liest `node_modules` und Bauergebnisse) · Ordner weiter
  durchgehen und um Versioniertes ergänzen
- **Entscheidung:**
  - **Der Index ergänzt den Gang durch die Ordner** (`git::tracked`), auch in geholten Submodulen.
    Nicht versionierte ausgeschlossene Ordner bleiben zu.
  - **Der Scan der Sperrdateien liest alles Versionierte**, gleich wie der Ordner heißt. In
    `node_modules`, `vendor`, `.venv` und `venv` zählen nur Sperrdateien. Manifeste mitgelieferter
    Pakete ohne eigene Sperrdatei gelten nicht als offen, sonst stünde dort jedes einzelne.
  - **Ist der Index nicht lesbar**, steht `.git/index` unter „Nicht geprüft“.
  - **Die Freigabe von Projekten** findet Agenten-Einstellungen auch in übergangenen Ordnern wie
    `target`, wenn sie in Git stehen. Ein Klon bringt sie mit.
  - **Die übrigen Suchen** (Manifeste beim Anheben, Probeordner, Reste alter Versionen, Suchen und
    Ersetzen, Design, Ändern per Klick) ergänzen, was nur `.gitignore` ausschließt. Ihre eigenen
    Namenslisten gelten weiter. Versionierte `.env`-Dateien kommen nicht in den Probeordner.
  - **Die Suche nach Zugangsdaten** las schon immer den Index und bleibt, wie sie ist.
  - **Der Release-Job** nennt die drei Gradle-Dateien einzeln als bekannte Lücken (ADR-0092). Sie stehen
    in der Stückliste als nicht erfasst, jede andere Lücke bricht das Release weiter ab.
- **Grenzen:** Gradle liest DEVwerft weiterhin nicht, es steht jetzt aber unter „Nicht geprüft“.
  Mitgelieferte Pakete ohne jede Sperrdatei im Projekt fallen nicht auf.
- **Folgen:** Manche Projekte zeigen erstmals „Nicht alles geprüft“ oder neue Funde. Neuer Code, der ein
  Projekt durchsucht, nimmt `git::overlooked` oder `git::tracked_below` dazu.
