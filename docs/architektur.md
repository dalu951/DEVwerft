# Architektur

Landkarte für Menschen und Agenten. Regeln und Befehle stehen in [AGENTS.md](../AGENTS.md),
Begründungen in den [ADRs](adr/README.md).

## Ein Aufruf durch die Schichten

```text
Svelte-Komponente   src/lib/components/GitView.svelte
  → Aufruf          src/lib/git.ts                      invoke("git_status", …)
  → Tauri-Befehl    src-tauri/src/commands/git.rs       #[tauri::command], ohne Fachlogik
  → Kern            crates/devwerft-core/src/git/       Fachlogik, getestet in tests/git_repo.rs
```

Lang laufende Arbeit (Sitzungen, Abläufe, Forschung) meldet Fortschritt über einen Tauri-Kanal.
Die Oberfläche hängt sich nach einem Ansichtswechsel mit `…_attach` wieder an. Blockierende
Arbeit läuft über `commands::blocking`, nicht im UI-Thread.

### Einen Befehl hinzufügen

1. Test und Funktion im passenden Kernmodul.
2. Befehl in `src-tauri/src/commands/<bereich>.rs`.
3. Eintragen in `tauri::generate_handler!` in `src-tauri/src/lib.rs`. Neue Bereiche zusätzlich
   in `src-tauri/src/commands/mod.rs` und in der Tabelle unten.
4. Typisierter Aufruf in `src/lib/<bereich>.ts`, `invoke` aus `#lib/tauri`. Rust-Typen werden dort von Hand gespiegelt.
5. Komponente und Texte in `src/lib/i18n/messages/`. Neue Meldungen aus Rust bekommen ihre
   englische Fassung in `src/lib/i18n/core/` (ADR-0089).

### Agenten und ihren Code starten

Alles, was ein Agent ist oder was ein Agent geschrieben hat (Tests, Builds), startet über
`sandbox::command` oder einen Weg, der es nutzt: `SessionProcess::start_command`,
`PatientRunner`. Nie direkt mit `Command::new`, sonst fehlt der Schutz
([ADR-0043](adr/0043-agenten-abschotten.md)). Unter Windows startet sich die App dafür selbst noch
einmal, deshalb ruft `main` zuerst `sandbox::play_role()` auf. Wer das Modell eines Agenten kennt, nennt
es über `sandbox::command_reaching`, sonst sperren Netzregeln es mit
([ADR-0090](adr/0090-abschottung-windows-und-netzregeln.md)). `SystemDirRunner` ist für eigene Aufrufe der App,
etwa Git.

Wer selbst wartet, nutzt `sandbox::finish`: mit Zeitgrenze, anhaltbar und samt allen Kindprozessen
([ADR-0050](adr/0050-zeitlimit-und-anhalten.md)).

Jeder Agentenlauf braucht außerdem einen Zähler aus `commands::history::meter`. `HarnessAgent`
verlangt ihn beim Anlegen, fragt vor jedem Schritt das Budget und schreibt den Verbrauch auf. Wer
`SessionProcess` direkt startet, ruft vorher `Meter::allow` und danach `Meter::add`
([ADR-0049](adr/0049-budget-bremst-jeden-agentenstart.md)). `tests/budget.rs` kennt alle
Startwege und schlägt bei einem neuen fehl. Startet der Mensch den Agenten, ruft die Oberfläche
den Befehl über `withBudget` (`src/lib/budget.svelte.ts`) auf.

Schreibt die App selbst Agenten-Einstellungen ins Projekt, weil der Mensch es gerade veranlasst
hat, geschieht das in `trust::keep`. Sonst hält der nächste Start an und fragt nach
([ADR-0051](adr/0051-vertrauenspruefung-fuer-projekte.md)).

### Neue Pakete

Bevor Code aus frisch hinzugefügten Paketen läuft, prüft `care::PackageGate` sie. Ein neuer Weg,
der nach einem Agenten Tests oder Builds startet, legt die Schranke vor der Arbeit des Agenten an
und ruft sie vor der ersten Prüfung auf. Aktualisierungen laufen nur über `care::commit_updates`
oder `update_all`, nie direkt über das Paketwerkzeug
([ADR-0052](adr/0052-neue-pakete-pruefen-und-wartefrist.md)).

### Fremde Texte in Aufträgen

Issues, Pull Requests, Kommentare, CI-Protokolle und Notizen aus dem Netz sind Daten, keine
Anweisungen. Sie kommen nur über `foreign::clean`, `clean_line` oder `clean_diff` und in
`foreign::fence` in einen Auftrag, nie in das Ziel des Nutzers
([ADR-0046](adr/0046-fremde-texte-als-daten.md)). Neue Wege gehören in
`crates/devwerft-core/tests/foreign.rs`.

### Fehler, die niemand sieht

Was im Hintergrund schiefgeht, kommt mit `diagnostics::fault` ins Protokoll, nie mit `eprintln!`. Der
Anlass ist ein fester Satz, die Einzelheiten werden bereinigt. Können Worte des Nutzers oder eines
Agenten darin stehen, nimm `diagnostics::private_fault`
([ADR-0055](adr/0055-fehlerbericht-ohne-telemetrie.md)).

### Dateien zurücksetzen

Freie Sitzungen gehen nur über `checkpoint::Checkpoints` zurück, „Mein Produkt“ nur über
`journey::travel`, nie direkt mit Git. Wer den Verlauf für einen Agenten zusammenfasst, nimmt
`SessionRecord::standing`: Zurückgenommene Aufträge zählen darin nicht mehr
([ADR-0075](adr/0075-zurueck-und-abzweigen-in-sitzungen.md)).

### Unterbrochene Arbeit

Nutzungsgrenzen erkennt nur `harness::limit`, alles andere wertet `SessionEvent::Limit` aus. Von selbst
geht Arbeit nur weiter, wenn der Mensch sie vorgemerkt hat, mit `BudgetRule::Strict` und nur, wenn
die Anmeldung des Agenten es erlaubt. Ein neuer Schritt im geführten Ablauf braucht einen Eintrag in
`flow::progress`, sonst läuft er nach dem Fortsetzen doppelt
([ADR-0079](adr/0079-unterbrochene-arbeit-fortsetzen.md)). Pins der Projektleitung merken sich selbst vor,
je Pin einmal. Ihre Zeit steht am Pin (`Thread::again`), nicht in `PlannedStore`
([ADR-0117](adr/0117-pins-nach-nutzungsgrenze.md)).

### Mit oder ohne Aufsicht

Jeder Agentenstart holt seine Umgebung aus `commands::models::session_env` und sagt dabei, ob gerade ein
Mensch ihn angestoßen hat (`Watch::Present`) oder nicht (`Watch::Alone`). Manche Abos erlauben nur das
Erste. Was von selbst startet, fragt vor seiner Vorbereitung `commands::logins::permit`, damit weder
Termin noch Versuch verbraucht wird ([ADR-0081](adr/0081-konten-und-abo-regeln-je-agent.md)).

### Was auf den Menschen wartet

Hält Arbeit an, bis der Mensch etwas tut, gehört das in den Posteingang: eine Quelle in
`inbox::sources`, und bei jeder Änderung `commands::inbox::poke`. Eigene Mitteilungen braucht es dann
nicht ([ADR-0062](adr/0062-posteingang.md)).

## Kernmodule (`crates/devwerft-core/src`)

| Modul | Zuständig für |
|---|---|
| `attachments` | Bilder und Dateien an Aufträgen: Ablage je Auftrag außerhalb des Projekts, Art und Größe prüfen, Weitergabe an jeden Agenten (ADR-0065) |
| `backup` | Sicherung: Stände je Projekt, Wiederherstellung, Spiegel bei weiteren Diensten, Daten der App (ADR-0042); dazu `sealed` und `key` (Stände mit Passwort geschützt) und `rehearsal` (Rückweg proben) (ADR-0132) |
| `awake` | Hält den Rechner wach, solange Agenten arbeiten: wann die Sperre gilt, je Betriebssystem ein Weg (ADR-0116) |
| `automation` | Eigene Automationen in Klartext: `words` (liest aus einem Satz, wann etwas läuft, ADR-0121), `schedule` (Termine), `events` (was seit dem letzten Blick geschah), `chain` (was auf was warten darf), `store` (wer wann starten darf), `again` (Wiederholung nach einer Nutzungsgrenze, ADR-0152), `brief` und `work` (Auftrag und Ausführung), `suggest` (Vorschläge aus wiederholten Aufträgen im Verlauf, ADR-0159) (ADR-0077, ADR-0139) |
| `browse` | Links im Browser und Dateien im Standardprogramm öffnen, unter Linux mit der Umgebung des Nutzers statt der des AppImage (ADR-0105) |
| `care` | Repo-Pflege: Branches, Abhängigkeiten, Sicherheit, Releases, Triage; dazu `lockfiles` (Sperrdateien aller Paketmanager, ADR-0047), `packages` (neue Pakete prüfen, Wartefrist, ADR-0052; `raise` hebt einzelne Pakete auf eine neue Hauptversion; `close` schließt damit bekannte Lücken ohne Agenten, ADR-0114; Python, PHP, Ruby und Yarn im Probeordner, ADR-0084), `bom` (Stückliste eines Projekts, auch für die eigenen Releases, ADR-0092), `npm` (Ausweg um einen Fehler in npm 10, ADR-0114), `licenses` (Lizenzen der Pakete in drei Gruppen, Lizenztexte zum Mitliefern, ADR-0131), `leaks` (verratene Schlüssel auch in alten Commits, offen bis zum Sperren, ADR-0142), `guide` (stimmen Befehle und Pfade in `AGENTS.md` noch?), `autopilot` (Zeitplan, eigene Vorschläge zusammenführen, bei roter CI zerlegen und frisch halten, ADR-0156; neue Versionen vorbereiten, ADR-0160), `changelog` (Abschnitte lesen, schreiben und ergänzen), `health` (lange Dateien, Doppeltes und Unbenutztes messen, Verlauf aus Git, ein kleiner Aufräumschritt im Monat, ADR-0161) und `watch` (Sicherheitswache) |
| `checkpoint` | Stand aller Dateien vor jedem Auftrag einer freien Sitzung, in einem eigenen Repository außerhalb des Projekts; Vorschau und genaues Zurücksetzen (ADR-0075) |
| `ciwatch` | Rote CI erkennen, einmal neu starten, wackelige Tests merken und echte Fehler vom Agenten reparieren lassen, mit Schutz vor Schleifen |
| `copies` | Arbeitskopien paralleler Agenten startklar machen: Einrichtungsbefehl, mitgenommene Dateien, eigener Port, Ort, Speicherplatz (ADR-0076); `supply` spielt vor Prüfungen in einer Kopie die Pakete ein (ADR-0095) |
| `damaged` | Beschädigte Zustandsdateien: `read` legt den Inhalt einmal beiseite und fängt leer an, `halts` hält Agenten an, wenn dort Grenzen standen (ADR-0105) |
| `design` | Aussehen der gebauten Software: Wahl, abgeleitete Variablen, Regeln für Agenten |
| `diagnostics` | Protokoll und Absturzfänger, bereinigt und nur auf dem Rechner (ADR-0055) |
| `ecc` | ECC finden, einrichten, prüfen; Skills verwalten |
| `evals` | Agenten und Modelle mit gleichen Übungsaufgaben vergleichen |
| `explain` | Auswahlfragen eines Agenten ausführlich und ohne Fachwörter erklären, nur lesend (ADR-0107) |
| `files` | Dateibaum, Editor, Suchen und Ersetzen; hält jeden Pfad im Projektordner |
| `flow` | Geführter Feature-Ablauf: Plan, Branch, Tests zuerst, Umsetzung, Review, Prüfung, Übergabe; `progress` hält jeden fertigen Schritt fest, damit es nach einer Unterbrechung dort weitergeht (ADR-0079) |
| `foreign` | Texte von Dritten bereinigen und kennzeichnen, bevor sie in Aufträge kommen (ADR-0046) |
| `forge` | Git-Dienste hinter dem Trait `Forge`: GitHub, Gitea/Forgejo, GitLab, Bitbucket, Azure DevOps; `paging` lädt ganze Listen, `polite` hält Wartezeiten ein (ADR-0060), `landing` führt genau einen Commit zusammen (ADR-0124) |
| `git` | Lokales Git hinter `Repo`: Status, Diff, Commit mit Hooks, Signatur und LFS (ADR-0045), Stash, Abgleich, Konflikte, Worktrees, `afar` für die Ansicht am Handy (ADR-0078); `graph` = Verlauf mit Zweigen, `origin` = Herkunft je Zeile und Dateiverlauf, `replay` = alte Stände in einem eigenen Ordner (ADR-0080), `tracked` = versionierte Dateien für alle Suchen, auch in ignorierten Ordnern (ADR-0096), `leftover` = übrig gebliebene Konfliktzeichen vor jedem Übernehmen (ADR-0102) |
| `harness` | Agenten starten und ihre Ausgabe in einheitliche `SessionEvent` übersetzen; `opencode.rs` gleicht Version 1 und 2 an (ADR-0048), `versions.rs` ordnet die installierte Version ein (ADR-0059), `shim.rs` findet Programme aus npm unter Windows (ADR-0061), `unchecked.rs` ersetzt die Prüfung von Claude Code bei eigenen Modellen (ADR-0067), `dialog.rs` ist der Vertrag für Agenten, die nachfragen: `acp.rs` für Kimi Code, OpenCode, Qwen Code, Gemini CLI und Antigravity CLI, `codex.rs` für den App Server von Codex, `form.rs` übersetzt ihre Fragen, `harmless.rs` erkennt Befehle, die nur lesen (ADR-0082, ADR-0086), `kimi.rs` sperrt Kimi Werkzeuge, `antigravity.rs` startet Antigravity CLI mit Regeln je Freiheitsstufe, `retired.rs` nennt privaten Gemini-Konten den Ausweg (ADR-0093), `limit.rs` erkennt Nutzungsgrenzen und ihr Ende (ADR-0079) |
| `history` | Verlauf von Sitzungen und Abläufen, Verbrauch, Budgets; `meter` bremst jeden Agentenstart (ADR-0049), `queue` hält Nachrichten an arbeitende Agenten (ADR-0070), `excerpt` schneidet Stücke fürs Handy (ADR-0078). `archive` sucht und räumt auf, `adopt` übernimmt aus dem Terminal, `handoff` übergibt an andere Agenten (ADR-0066); `reset` weiß, was nach einem Zurücksetzen noch gilt (ADR-0075); `planned` merkt vor, was von selbst weitergeht (ADR-0079), `recover` findet beim Start, was mit der App abbrach (ADR-0099), `paused` sammelt, was an einer Grenze wartet (ADR-0103) |
| `hunt` | Geführte Fehlersuche: findet den Commit, seit dem ein Befehl scheitert, und schreibt den Auftrag zum Erklären (ADR-0080) |
| `ideas` | Vorschläge für nächste Schritte und ihre Übernahme in die Roadmap |
| `inbox` | Posteingang „Wartet auf dich“: Einträge aus allen Bereichen, Schlummern, Mitteilungen, Hinweis über ntfy (ADR-0062); `week` zählt, was in der vorigen Woche in allen Projekten lief (ADR-0147) |
| `journey` | „Mein Produkt“: der durchgehende Weg von der Idee zum gepflegten Produkt (ADR-0039); `travel` geht mit Code, Daten und Plan zurück, `rehearse` probiert Umstellungen an einer Kopie (ADR-0069), `marks` benennt Stände und hält sie samt Daten fest (ADR-0130), `copy` macht aus einem fertigen Produkt ein zweites, `naming` gibt ihm seinen Namen (ADR-0145), `draft` hält die angefangene Aufgabe fest (ADR-0079); `afar` ist der Auszug fürs Handy (ADR-0078), `outset` beginnt aus einer Idee vom Handy genau ein Projekt (ADR-0126); `report` sagt nach jeder Prüfung, was erneuert und was offen ist (ADR-0128); `effort` schätzt Dauer und Kosten, zählt mit und hält die Grenze der ersten Fassung (ADR-0111); `struggle` merkt sich, was bei einem festgefahrenen Schritt schon versucht wurde, `rescue` sucht die Ursache, zerlegt und schlägt Wege vor (ADR-0112); `cover` teilt an der Nutzungsgrenze die Vertretung ein (ADR-0120); `hours` merkt den Bau für eine Uhrzeit vor und hält feste Arbeitszeiten ein (ADR-0149); `thrift` gibt einfache Schritte einem kleineren Modell und nach dem ersten Fehlschlag zurück (ADR-0137); `keys` verwahrt Zugangsschlüssel im Schlüsselbund und gibt sie nur dem laufenden Produkt (ADR-0129); `overhaul` entscheidet, wann eine neue Hauptversion vorgeschlagen wird und was „Später“ heißt, `annex` stellt in einer Kopie um und übernimmt nur mit bestandenen Klickwegen (ADR-0141); `taste` merkt sich nach einem Ja Vorlieben für neue Produkte (ADR-0146) |
| `lead` | Projektleitung mit Pins (ADR-0110): `board` = wer wann startet und welche Datei wem gehört, `area` = Bereiche, `plan` = Auftrag und Antwort der Leitung, `work` = Ablauf eines Pins bis zum Übernehmen, `pace` bremst Prüfungen, `store` = Ablage, `afar` = Auszug und Entscheidungen fürs Handy (ADR-0144) |
| `learn` | Gelernte Regeln in der `AGENTS.md` eines Projekts |
| `logins` | Womit ein Agent angemeldet ist und ob er damit ohne Aufsicht arbeiten darf: `detect` erkennt die Art, `rules` kennt die Regeln der Anbieter mit Quelle und Datum, `route` leitet auf Wunsch um (ADR-0081) |
| `mcp` | MCP-Server für alle Agenten eintragen |
| `models` | Eigene Modell-Backends (OpenAI- oder Anthropic-kompatibel); `check` prüft Kontext, Streaming, Werkzeuge, Tempo und ob das Modell Bilder versteht, und liefert die Werte für jeden Agenten (ADR-0057); `local` richtet ein Modell auf diesem Rechner ein und betreibt dafür ein eigenes Ollama (ADR-0068) |
| `preview` | Ändern per Klick (ADR-0071): Vorschau als Bild mit wählbaren Elementen, Fundstelle im Quelltext, Texte direkt tauschen, angeheftete Wünsche als Auftrag; `preview::split` trennt Wunsch und Angaben für den Agenten |
| `process` | Der eine Weg, Programme zu starten, unter Windows ohne Konsolenfenster (ADR-0061), aus dem AppImage mit der Umgebung des Nutzers (ADR-0105) |
| `project` | Projekte anlegen, Startvorlagen, Projektliste, Startseite; `blocks` = Web-Apps mit Datenbank, Anmeldung, Gruppen, Rollen, Kontosperre, CSV-Tabellen, Erinnerungen, E-Mails, Fotos und Dateien (ADR-0064, ADR-0108, ADR-0122, ADR-0140, ADR-0143, ADR-0153), `occupancy` = wer sich den Projektordner teilen darf (ADR-0098) |
| `proof` | Testen die Tests etwas (ADR-0083): `watch` meldet entfernte, übersprungene und nie gelaufene Tests, `prove` baut kleine Fehler in eine Kopie ein und misst die Abdeckung geänderter Zeilen, `brief` macht daraus Aufträge |
| `publish` | Fertige Produkte online stellen: sauber bauen, prüfen, Netlify, eigener Webspace, eigener Server oder Paket dafür (ADR-0044, ADR-0064); `server` richtet Produkte mit Anmeldung auf dem eigenen Server ein und wechselt dort geprüft, `ssh` ist die Verbindung (ADR-0163), `server/guard` richtet dort den kleinen Wächter ein (ADR-0164), `server/copies` und `kopien.cjs` nehmen Einträge mit, kopieren sie dort täglich und holen sie zurück (ADR-0165); `homescreen` ergänzt Name und Symbol für den Startbildschirm (ADR-0109), `offline` einen Service Worker für unterwegs (ADR-0119); `exchange` überträgt, `live` sieht an der echten Adresse nach, notfalls kommt die vorige Fassung zurück (ADR-0136); `draft` zeigt eine Fassung erst unter eigener Adresse und hebt ihre Dateien zum Übernehmen auf (ADR-0151); `sharing` ergänzt Titel, Beschreibung und Bild beim Teilen, `links` findet Verweise ins Leere, `markup` liest dafür HTML (ADR-0158); `shipped` sagt, welche fremden Pakete hinausgehen, `shield` sucht Lücken in der Fassung im Netz und entscheidet, ob die Korrektur ohne Nachfrage online darf (ADR-0162) |
| `research` | Forschung vor dem Feature-Ablauf, Ludmanager-Wissen |
| `review` | Eingehende Pull Requests prüfen: `plan` teilt den Diff in Portionen, `review` prüft sie mit einem oder zwei Agenten, `estimate` schätzt die Kosten vorab (ADR-0087) |
| `roadmap` | Roadmap planen, ändern, terminieren, exportieren |
| `sandbox` | Agenten und ihre Tests abgeschottet starten: Regeln, bubblewrap, Landlock, Seatbelt (ADR-0043), eigene Konten unter Windows (`windows/`, dazu `crates` für Rust-Pakete) und der Filter für erlaubte Ziele im Netz (`net/`, ADR-0090). Beendet Läufe samt Kindprozessen (ADR-0050) |
| `share` | Produkt für kurze Zeit am eigenen Handy ansehen: nur im Heimnetz, nur mit Code, nur die Dateien aus `publish::prepare`; `product` startet Produkte mit Datenbank eigens dafür, `relay` reicht das eine freigeschaltete Gerät durch (ADR-0133); `network` nennt die eigenen Netze (ADR-0109) |
| `space` | Wie viel Platz DEVwerft belegt, was davon entbehrlich ist, Warnung bei wenig Platz (ADR-0148); `disk` misst und löscht, ohne Verweisen zu folgen |
| `storage` | Atomar schreiben, Dateien sperren, Ausgaben begrenzen |
| `stranger` | Fremdenblick vor dem Veröffentlichen: Zeilenrechte lesen, als Fremder und zweiter Nutzer nachsehen (ADR-0053); `trial` startet Bausteine selbst und probiert sie mit Testkonten aus, auch über Gruppen hinweg und mit jeder Rolle (ADR-0064, ADR-0108, ADR-0143) |
| `takeover` | Angefangenes aus Baukästen übernehmen (ADR-0127): `unpack` holt Ordner und ZIP sicher in eine eigene Kopie, `survey` erkennt Baukasten, fremde Dienste und fehlende Angaben; ein Merker im Git-Ordner sagt, dass ein Projekt übernommen ist |
| `talks` | Gespräche in Pull Requests (ADR-0088): Zeilen einordnen, Kommentare vom Agenten abarbeiten lassen, nach der Freigabe übertragen und antworten; die Dienste dazu liegen in `forge::talks` |
| `terminal` | Pseudo-Terminal, erkannte Projektaufgaben, Dev-Server-Adresse |
| `toolbox` | Git, Node.js und Agent ohne Administratorrechte installieren, Suchpfad, Anmelden per Klick (ADR-0104); `renew` erneuert nur Eigenes, `swap` tauscht mit Rückweg (ADR-0118) |
| `trial` | Probelauf im echten Browser: Browser finden oder laden, Produkt bereitstellen, Klickwege gehen, Bilder festhalten (ADR-0063); `keep` hebt bestandene Klickwege als dauerhafte Tests in `.devwerft/klickwege.json` auf (ADR-0125); `usable` misst die Bedienbarkeit mit axe-core und der Tabulatortaste (ADR-0072); `sight` vergleicht die Startseite mit dem zuletzt fertigen Stand (ADR-0138); `weigh` misst, wie viel sie am Handy lädt, und verkleinert zu große Bilder (ADR-0155); `portrait` macht ein Bild der Startseite zum Teilen, ohne Netz (ADR-0158) |
| `trust` | Hooks, MCP-Server, Plugins und Skills eines Projekts finden, freigeben lassen und bis dahin jeden Agentenstart anhalten (ADR-0051) |
| `upgrade` | Große Versionssprünge geführt umstellen (ADR-0091): `run` ist der Ablauf in einer Arbeitskopie, `guide` holt die Umstiegsanleitung, `finds` sucht Fundstellen und Reste, `brief` = Aufträge, `store` merkt sich Ergebnisse, `checkpoint` den letzten fertigen Schritt zum Fortsetzen (ADR-0157) |
| `uptime` | Wächter für veröffentlichte Produkte: Seite, Zertifikat, Domain und Fehler im Betrieb (ADR-0073); `Watch::verdict` fasst alles in einem Wort zusammen (ADR-0144), `Cause` nennt Ursachen außerhalb des Programms (ADR-0150); `reports` holt ab, was Menschen im Produkt melden, und macht daraus erst auf Klick einen Wunsch (ADR-0154); `guard` liest, was der Wächter auf dem eigenen Server gesehen hat (ADR-0164) |
| `url` | Strenge Prüfung von Adressen |
| `vault` | Kopien der Produktdaten außerhalb der Reichweite des Agenten (ADR-0069); `table` zeigt und berichtigt einzelne Einträge (ADR-0134); `hold` nimmt Kopien vom Aufräumen aus, `album` hält die Startbilder der Stände (ADR-0130) |

Ob die neuesten Agenten noch zur App passen, prüft `scripts/agent-watch.mjs` mit echten Programmen
und einem nachgebauten Modell, täglich in der CI. Nach Änderungen an `harness` lokal ausführen:
`node scripts/agent-watch.mjs --checked` ([ADR-0059](adr/0059-vertraeglichkeitswaechter.md)).

Ob die Wege durch die fertige App noch funktionieren, prüft `npm run e2e` unter Linux und Windows: echte App,
nachgebauter Agent, nur Tastatur ([ADR-0085](adr/0085-kernwege-ende-zu-ende.md)). Unter Linux braucht es Xvfb und
`webkitgtk-webdriver` (bis Ubuntu 24.04 `webkit2gtk-driver`), unter Windows den Treiber aus
`scripts/edge-driver.ps1` in `DEVWERFT_EDGE_DRIVER`, dazu vorher `npm run build` und
`cargo build -p devwerft --features tauri/custom-protocol`. Bilder vom Fehler liegen in `target/e2e`.
`e2e/leerer-rechner.test.mjs` beginnt ohne Git, Node.js und Agent ([ADR-0104](adr/0104-vom-leeren-rechner-zum-agenten.md)).
Fertige Pakete prüfen `npm run e2e:installation` (Windows) und `scripts/dmg-check.sh` (macOS,
[ADR-0106](adr/0106-kernwege-und-pakete-unter-windows.md)).

Daten veröffentlichter Fassungen liegen in `e2e/altdaten/<Fassung>`, angelegt von der alten App selbst mit
`fuellen.mjs`. `npm run e2e` öffnet sie, `npm run e2e:update` lässt die alte App sich selbst aktualisieren
([ADR-0105](adr/0105-alte-daten-und-beschaedigte-dateien.md), Ablauf in [release.md](release.md)).

„Mein Produkt“ ohne Oberfläche mit einem echten Agenten durchspielen: Beispiel
`crates/devwerft-core/examples/probelauf.rs`, mit Mitschrift und Kostengrenze.

## Befehlsbereiche (`src-tauri/src/commands`)

Meist heißt der Bereich wie sein Kernmodul. Abweichungen und Hintergrunddienste:

| Datei | Kern | Besonderheit |
|---|---|---|
| `archive` | `history::archive`, `adopt`, `handoff` | Bereich „Verlauf“. Hintergrund: hält die Suche bereit, wendet die Aufräumregel an |
| `attachments` | `attachments` | liest unter Linux die Zwischenablage selbst, räumt beim Start auf |
| `automation` | `automation` | Hintergrund: prüft Termine, fragt den Git-Dienst ab und liest Wächter und Autopilot, startet Agenten, meldet an den Posteingang |
| `autopilot` | `care::autopilot` | Hintergrund: Zeitplan, Tray, Benachrichtigungen, geprüfte Updates zusammenführen (ADR-0124), rote zerlegen (ADR-0156), neue Versionen vorbereiten (ADR-0160), Aufräumen anstoßen (ADR-0161) |
| `awake` | `awake` | Hintergrund: folgt der Liste der laufenden Agenten (`projects::Agents`) |
| `backup` | `backup` | Hintergrund: sichert und spiegelt, spielt App-Daten ein |
| `care` | `care` | |
| `checkpoints` | `checkpoint` | hält vor jedem Auftrag fest, setzt zurück, zweigt ab; räumt mit dem Verlauf auf |
| `checks` | `flow` | Zeitlimit für Prüfungen und ihr Ausführer |
| `ciwatch` | `ciwatch` | Hintergrund: prüft CI aller Projekte |
| `damaged` | `damaged` | Hinweis oben in der App (`DamagedNotice.svelte`) |
| `design` | `design` | |
| `diagnostics` | `diagnostics` | wird vor allem anderen eingeschaltet, sieht auch Fehler der Oberfläche |
| `ecc` | `ecc` | nur Status |
| `evals` | `evals` | |
| `explain` | `explain` | auf Klick, mit dem Agenten, der gefragt hat |
| `files` | `files` | |
| `flow` | `flow` | eigener Thread je Ablauf |
| `forge` | `forge` | Konten und Tokens (Schlüsselbund) |
| `licenses` | `care::licenses` | liest nur lokal, auf Klick speichert es die Lizenztexte |
| `git` | `git` | hält den berechneten Verlauf im Speicher |
| `git_sync` | `git::sync` | Holen, Pull, Push, Merge, Rebase, Remotes. Was den Ordner ändert, belegt ihn vorher (ADR-0099) |
| `health` | `care::health` | misst nur lokal; Aufräumen läuft im Hintergrund in einer Arbeitskopie, auf Klick oder vom Autopiloten (ADR-0161) |
| `history` | `history` | |
| `hunks` | `git::review` | Ansicht „Prüfen“ |
| `hunt` | `hunt` | eine Suche je Projekt, läuft im Hintergrund, Ergebnis nur im Speicher |
| `upgrade` | `upgrade` | eine Umstellung je Projekt, läuft im Hintergrund in einer Arbeitskopie; überträgt erst auf Klick; setzt auf Klick am letzten fertigen Schritt fort |
| `proof` | `proof` | eine Probe je Projekt und eine je Ablauf, läuft im Hintergrund, Ergebnis nur im Speicher |
| `ideas` | `ideas` | Hintergrund: sucht nach Schritten und Merges |
| `inbox` | `inbox` | Hintergrund: sammelt, meldet auf Rechner und Handy; Schlüssel für ntfy im Schlüsselbund |
| `preview` | `preview`, `journey`, `design` | hält je Projekt eine Vorschau offen; kleine Änderungen speichert `journey::retouch` ohne Agent |
| `leaks` | `care::leaks` | Verratene Schlüssel suchen und abhaken; gibt höchstens die letzten vier Zeichen heraus (ADR-0142) |
| `keys` | `journey::keys` | Zugangsschlüssel eines Produkts eintragen, löschen, aufschieben; gibt Werte nie an die Oberfläche (ADR-0129) |
| `journey` | `journey`, `trial` | arbeitet im Hintergrund, setzt nach Neustart fort; zeigt Bilder des Probelaufs und lädt auf Klick einen Browser; liefert Schätzung, Verbrauch und Grenze (ADR-0111), auch je Schritt und Modell (ADR-0137); richtet einen anderen Agenten als Vertretung ein (ADR-0112) und nennt, wer einspringen könnte und wie er abrechnet (ADR-0120); nimmt die Antwort auf eine vorgeschlagene Umstellung an (ADR-0141) |
| `lead` | `lead` | Gespräch mit der Projektleitung; Pins laufen im Hintergrund in eigenen Arbeitskopien, übernommen wird je Projekt nacheinander |
| `learn` | `learn` | |
| `link` | Crate `devwerft-link` | Kopplung und Fernsteuerung vom Handy; `look_again` meldet Pausen, wartende Produkte, Störungen im Netz und wartende Pins von selbst (ADR-0103, ADR-0144) |
| `records` | `vault::table` | Einträge des Produkts nur für die Oberfläche am Rechner; Fehler stehen nie im Protokoll (ADR-0134) |
| `remote` | `history`, `journey`, `lead`, Crate `devwerft-link` | Anfragen des Handys: Verlauf, Unterhaltung, Folgenachrichten, „Mein Produkt“, neue Produkte (ADR-0126), Pins (ADR-0144), Änderungen, Pull Requests und CI (ADR-0078) |
| `local_models` | `models::local` | lokales Modell einrichten, läuft im Hintergrund weiter; jeder Agentenstart weckt die Laufzeit |
| `logins` | `logins` | Konten und Regeln anzeigen; `permit` prüft, was von selbst starten will |
| `mcp` | `mcp` | |
| `models` | `models` | höchstens eine Probe gleichzeitig |
| `own_server` | `publish` | eigenen Server verbinden, ansehen, Docker nach Klick einrichten, Link fürs erste Konto; das Passwort liegt im Schlüsselbund (ADR-0163) |
| `server_guard` | `publish`, `uptime` | kleiner Wächter auf dem eigenen Server: einrichten, ausschalten, Probe schicken; Hintergrund: holt alle sechs Stunden seinen Verlauf (ADR-0164) |
| `packages` | `care::packages` | Wartefrist für neue Paketversionen, gemeinsam für alle Projekte |
| `space` | `space`, `copies` | Übersicht und Löschen auf Klick; Hintergrund: alte Pakete in ruhenden Arbeitskopien (ADR-0148) |
| `parallel` | `copies`, `git::worktree` | Agenten in eigenen Arbeitskopien; gibt jedem Agenten seinen Port mit; `parallel_secure` sichert Offenes im Projektordner vor dem Übernehmen (ADR-0102) |
| `project` | `project::create` | Projekt anlegen, Voraussetzungen |
| `projects` | `project::registry` | Projektliste, Startseite, laufende Agenten; `Agents::claim` belegt den Ordner (ADR-0098) |
| `queue` | `history` | Nachrichten einreihen und sofort sagen, während ein Agent arbeitet; abgeschickt werden sie in `sessions` |
| `publish` | `publish` | Vorbereiten und Übertragen getrennt, Zugänge im Schlüsselbund; offene Daten brauchen ein eigenes Ja; nach dem Übertragen Prüfung online (ADR-0136); Entwurf zeigen, übernehmen, verwerfen (ADR-0151); Vorschau beim Teilen (ADR-0158) |
| `research` | `research` | |
| `resume` | `history::planned`, `flow::progress` | setzt Unterbrochenes fort (ADR-0079). Hintergrund: startet Vorgemerktes zur vereinbarten Zeit. `recover` meldet beim Start, was unterbrochen wurde (ADR-0099) |
| `review` | `review` | Hintergrund: neue Pull Requests |
| `roadmap` | `roadmap` | |
| `sandbox` | `sandbox` | Stand und Einstellungen des Schutzes, Einrichtung unter Windows; schaltet ihn beim App-Start ein |
| `security_watch` | `care::watch` | Hintergrund: OSV-Abgleich |
| `sessions` | `harness` | freie Sitzungen, Rückfragen live, startet eingereihte Nachrichten nacheinander (ADR-0070) |
| `setup` | `ecc::setup` | Agenten einrichten |
| `server_copies` | `publish`, `vault` | Hintergrund: holt einmal am Tag die neueste Kopie der Einträge vom eigenen Server; Kopien auflisten und zurückholen, Einträge beim ersten Mal mitnehmen (ADR-0165) |
| `shield` | `publish::shield`, `journey` | Hintergrund: vergleicht die Fassung im Netz mit OSV, zieht die Pflege vor, veröffentlicht Korrekturen nur mit Schalter je Produkt ohne Nachfrage (ADR-0162) |
| `share` | `share`, `publish` | eine Freigabe je Projekt, höchstens 30 Minuten, endet mit der App |
| `skills` | `ecc::skills` | |
| `speech` | Crate `devwerft-speech` | Diktieren; höchstens ein Diktat und ein Download gleichzeitig, das Schließen des Fensters schließt das Mikrofon |
| `suggest` | `automation::suggest` | Hintergrund: sucht stündlich im Verlauf nach Wiederholungen, solange kein Vorschlag offen und eine Woche vorbei ist (ADR-0159) |
| `takeover` | `takeover` | nimmt für private Git-Adressen das passende verbundene Konto |
| `talks` | `talks`, `forge::talks` | ein Durchgang je Pull Request, läuft im Hintergrund, sendet nur nach Freigabe; startet auch fehlgeschlagene CI-Läufe neu |
| `taste` | `journey::taste` | Vorlieben zeigen, vorschlagen, merken und ändern (ADR-0146) |
| `system` | | Autostart, Meldungen und die Erkennung des Store-Pakets unter Windows (ADR-0054) |
| `terminal` | `terminal` | |
| `toolbox` | `toolbox` | Karte „Was noch fehlt“; Installieren und Anmelden laufen im Hintergrund weiter; erneuert Eigenes, sobald nichts läuft |
| `trust` | `trust` | schaltet die Prüfung beim App-Start ein |
| `updates` | | App-Updates, nur in Release-Builds und nicht aus dem Microsoft Store |
| `uptime` | `uptime` | Hintergrund: sieht nach veröffentlichten Produkten; Schlüssel für deren Fehler und Rückmeldungen im Schlüsselbund. Fehler im Programm repariert der Weg zum Produkt (ADR-0150) |

## Oberfläche (`src`)

- `routes/+page.svelte` ist die Hülle mit Navigation. Ansichten werden mit `LazyView` erst bei
  Bedarf geladen.
- `lib/handbook.ts` baut das Handbuch aus `docs/handbuch` in die App ein (Ansicht „Handbuch“).
- `demo/desktop.ts` spielt in der Vorführung den Rechner (ADR-0094). Jede neue `Ask` braucht dort ein Beispiel. Was bei einem
  KI-Anbieter landen kann, muss in `companion.ts` durch `permit()`.
- `routes/begleiter` ist die Oberfläche der Handy-App. `lib/feed.ts` gleicht sie nach einer Pause mit dem Rechner ab (ADR-0101). Was das Handy neu können soll, wird eine `Ask`
  mit einer `Ability` in `devwerft-link` (ADR-0078): Antwort in `commands/remote.rs`, Schalter in
  `CompanionView`. Neue Nachrichten, die der Rechner ungefragt schickt, verstehen ältere Handys nicht. Was sofort
  ankommen soll, wird deshalb ein Feld in `Status` oder `Projects` (ADR-0103).
- `lib/*.svelte.ts` hält geteilten Zustand, `lib/*.ts` typisierte Aufrufe und reine Funktionen
  mit Tests daneben (`*.test.ts`).

## Wo liegen Daten?

| Ort | Inhalt |
|---|---|
| Repository des Nutzers, `.devwerft/` | `project.json` (Projektart), `roadmap.json`, `klickwege.json` (bestandene Klickwege) |
| Repository des Nutzers, `.git/devwerft/` | Kommentare aus „Prüfen“, PR-Reviews |
| Konfigordner der App | Projektliste, Konten ohne Tokens, Einstellungen, Budgets, Aufräumregel (`verlauf.json`), Schutz je Projekt, Freigaben (`trust.json`), Vorbereitung und Ports der Arbeitskopien (`arbeitskopien.json`), Aufräumen des Speicherplatzes (`speicherplatz.json`), Funde verratener Schlüssel ohne die Schlüssel (`verratene-schluessel.json`) |
| Lokaler Datenordner der App, `diagnose/` | Protokoll und letzter Absturz, ohne Schlüssel, Aufträge und Pfade |
| `~/.local/share/devwerft-werkzeuge`, unter Windows `%LOCALAPPDATA%\Programs\DEVwerft-Werkzeuge` | Git, Node.js und Agenten, die die App installiert hat (ADR-0104) |
| Lokaler Datenordner der App, `lokale-modelle/` | eigenes Ollama mit Modellen und Protokoll, Liste des Eingerichteten |
| Lokaler Datenordner der App, `fehlersuche/` | alte Stände während einer Fehlersuche, beim Start der App geleert |
| Cache-Ordner der App | `verlauf.sqlite`: Verzeichnis für Liste und Suche, jederzeit neu aufbaubar |
| Datenordner der App, `sitzungsstaende/` | je Ordner ein Bare-Repository mit den Ständen freier Sitzungen unter `refs/sitzung/<id>/`, für Agenten gesperrt; dort liegen auch die Stände geführter Abläufe |
| Datenordner der App, `fortsetzen/` | `geplant.json`: was wann von selbst weitergeht; `produkte/`: angefangene Aufgabe und angefangener Umbau je Produkt; `umstellungen/`: letzter fertiger Schritt je Umstellung; für Agenten gesperrt |
| Datenordner der App, `entwuerfe/` | je Projekt die Dateien des gezeigten Entwurfs mit Prüfsummen, bis er übernommen oder verworfen ist |
| Datenordner der App, `parallel/` | Verläufe paralleler Agenten, solange ihre Arbeitskopie besteht |
| Datenordner der App | Veröffentlichungen, Stand des Wächters (`uptime.json`), Lücken in der Fassung im Netz (`luecken.json`), Posteingang (`inbox.json`), Automationen (`automationen.json`), Vorschläge dafür (`automation-vorschlaege.json`), Umstellungen (`umstellungen.json`), Aufräumversuche (`codegesundheit.json`), Projektleitung (`projektleitung.json`), Verlauf, `papierkorb/`, Verbrauch, Ideen, Evals, Arbeitskopien, Paket-Zwischenspeicher der Agenten |
| Sicherungsordner, sonst Datenordner der App | je Projekt ein Bare-Repository mit Ständen unter `refs/devwerft/<zeit>/`, mit Passwort stattdessen ein Ordner aus `age`-Dateien samt verschlossenem Schlüssel, tägliche App-Daten |
| Datenordner der App, `sicherung-arbeit/` | Arbeitsordner für geschützte Sicherungen und Proben, beim Start der App geleert |
| Schlüsselbund | alle Tokens und Schlüssel |
| `localStorage` | Sprache, Erscheinungsbild, Voreinstellungen |

## Welcher Agent liest welche Regeldatei?

| Agent | Liest von sich aus | Hier gelöst durch |
|---|---|---|
| Codex, OpenCode, Kimi Code, Qwen Code | `AGENTS.md` | nichts nötig |
| Claude Code | `CLAUDE.md`, neuere Versionen ersatzweise `AGENTS.md` | `CLAUDE.md` bindet `AGENTS.md` ein |
| Gemini CLI | `GEMINI.md` | `GEMINI.md` bindet `AGENTS.md` ein |
| Antigravity CLI | `AGENTS.md` und `GEMINI.md` | nichts nötig |
| andere | je nach Werkzeug | `README.md` verweist auf `AGENTS.md` |

Projekte, die DEVwerft anlegt, bekommen dieselben drei Dateien
([ADR-0040](adr/0040-verstaendlich-fuer-jeden-agenten.md)).
