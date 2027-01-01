# Architekturentscheidungen (ADRs)

Eine ADR hält fest, warum etwas so gebaut ist. Neue ADR: nächste freie Nummer nach der
höchsten in dieser Liste, Datei `NNNN-kurzer-titel.md` mit Status, Kontext, Entscheidung und
Folgen, dann eine Zeile hier.

Die Nummern 0008, 0017, 0018 und 0020 sind mehrfach vergeben, 0023 und 0029 fehlen, weil
Pakete gleichzeitig entstanden sind. Sie bleiben so, damit alte Verweise gültig sind. Bei
diesen Nummern entscheidet das Thema, welche ADR gemeint ist.

| Nummer | Entscheidung |
|---|---|
| 0001 | [Tauri 2 mit Rust-Kern](0001-tauri-2-mit-rust-kern.md) |
| 0002 | [Bestehende Harnesses steuern statt eigenes Harness bauen](0002-harnesses-steuern-statt-nachbauen.md) |
| 0003 | [ECC nur über ecc-universal installieren](0003-ecc-nur-ueber-ecc-universal.md) |
| 0004 | [Lokales Git über eine eigene Schnittstelle, vorerst mit libgit2](0004-git-gitoxide-und-anbieter-adapter.md) |
| 0005 | [Mobile als Begleiter, Kopplung per iroh](0005-mobile-begleiter-mit-iroh.md) |
| 0006 | [Svelte 5 für die Oberfläche](0006-svelte-5-fuer-die-oberflaeche.md) |
| 0007 | [Skills modulweise über ecc-universal verwalten](0007-skills-ueber-ecc-modulweise-verwalten.md) |
| 0008 | [ECC unsichtbar im Hintergrund](0008-ecc-unsichtbar-im-hintergrund.md) |
| 0008 | [Git-Dienste über eine gemeinsame Schnittstelle, Tokens im Schlüsselbund](0008-git-dienste-und-zugangsdaten.md) |
| 0009 | [Repo-Pflege lokal, CI des Nutzers optional](0009-repo-pflege-lokal.md) |
| 0010 | [Sicherheits-Scan mit OSV und lokaler Suche nach Zugangsdaten](0010-sicherheits-scan-osv-und-lokale-geheimnissuche.md) |
| 0011 | [Spielprojekte mit Claude Code Game Studios auf ECC](0011-spielprojekte-mit-game-studios.md) |
| 0012 | [Geführter Feature-Ablauf mit eigener Prüfung](0012-gefuehrter-feature-ablauf.md) |
| 0013 | [Mitlaufende Roadmap im Repository mit kleiner Aufgaben-Schnittstelle](0013-mitlaufende-roadmap.md) |
| 0014 | [Modell-Backends und Abo-Zugang](0014-modell-backends-und-abo.md) |
| 0015 | [Kopplung Desktop ↔ Handy: Protokoll und Vertrauen](0015-kopplung-protokoll-und-vertrauen.md) |
| 0016 | [Projekt-Zentrale mit Projektliste und Startseite je Projekt](0016-projekt-zentrale.md) |
| 0017 | [Lücken bei den Git-Diensten schließen und Roadmaps im Vorlagenformat austauschen](0017-dienst-luecken-und-roadmap-vorlage.md) |
| 0017 | [Weitere Agenten: Codex, Kimi Code, OpenCode, Gemini CLI](0017-weitere-agenten.md) |
| 0018 | [Eingehende Pull/Merge Requests mit Agenten reviewen](0018-eingehende-prs-reviewen.md) |
| 0018 | [Sitzungsverlauf und Verbrauch](0018-sitzungsverlauf-und-verbrauch.md) |
| 0018 | [Übersetzung der Oberfläche (Deutsch, Englisch)](0018-uebersetzung.md) |
| 0019 | [Parallele Agenten in Git-Worktrees](0019-parallele-agenten-in-worktrees.md) |
| 0020 | [Änderungen von Agenten abschnittsweise prüfen](0020-aenderungen-abschnittsweise-pruefen.md) |
| 0020 | [Dateien, Code-Editor und Projektsuche](0020-dateien-editor-und-projektsuche.md) |
| 0020 | [Abgleich mit Remotes, Merge, Rebase und Konflikt-Editor](0020-git-abgleich-und-konflikte.md) |
| 0020 | [Modelle mit Übungsaufgaben vergleichen](0020-modell-evals.md) |
| 0020 | [Signierte Releases und Auto-Update](0020-signierte-releases-und-updater.md) |
| 0020 | [Eingebautes Terminal, Projektaufgaben und Dev-Server-Vorschau](0020-terminal-und-projektaufgaben.md) |
| 0021 | [Lernschleife: Erkenntnisse der Agenten als Projektregeln](0021-lernschleife.md) |
| 0022 | [MCP-Server für alle Agenten verwalten](0022-mcp-server-verwalten.md) |
| 0024 | [Verlauf für den geführten Feature-Ablauf](0024-verlauf-fuer-den-feature-ablauf.md) |
| 0025 | [CI-Wächter mit automatischer Reparatur](0025-ci-waechter.md) |
| 0026 | [Rückfragen und Freigaben live beantworten](0026-rueckfragen-und-freigaben-live.md) |
| 0027 | [Sicherheitswache mit stündlichem Abgleich der Schwachstellen-Datenbank](0027-sicherheitswache.md) |
| 0028 | [Autopilot für die Repo-Pflege](0028-autopilot-repo-pflege.md) |
| 0030 | [Implementierungsforschung vor dem Feature-Ablauf](0030-implementierungsforschung.md) |
| 0031 | [Ideen und nächste Schritte](0031-ideen-und-naechste-schritte.md) |
| 0032 | [Issue direkt zu Pull Request im geführten Feature-Ablauf](0032-issue-zu-pull-request.md) |
| 0033 | [Git-Komfort: Commit-Details, Stash, Verwerfen, Amend und Agent-Konflikthilfe](0033-git-komfort-stash-amend-konflikthilfe.md) |
| 0034 | [Git-Dienste mit PR-Aktionen, Issues und Klonen](0034-git-dienste-pr-aktionen-issues-klonen.md) |
| 0035 | [Verbrauchs-Budgets, Tagesverlauf und CSV-Export](0035-verbrauchs-budgets-und-verlauf.md) |
| 0036 | [Editor mit Suchen & Ersetzen, Vorschau und Einstellungen](0036-editor-ersetzen-vorschau-einstellungen.md) |
| 0037 | [Offline-Projektvorlagen und Oberflächen-Einstellungen](0037-projektvorlagen-und-oberflaechen-einstellungen.md) |
| 0038 | [Lint-, Coverage- und E2E-Smoke-Strategie](0038-test-lint-und-smoke-strategie.md) |
| 0039 | [„Mein Produkt“, der durchgehende Weg von der Idee zum gepflegten Produkt](0039-mein-produkt.md) |
| 0040 | [Repositories, die jeder Agent versteht](0040-verstaendlich-fuer-jeden-agenten.md) |
| 0041 | [Wandelbares Design der gebauten Software](0041-wandelbares-design-gebauter-software.md) |
| 0042 | [Sicherung und Spiegel](0042-sicherung-und-spiegel.md) |
| 0043 | [Agenten abgeschottet arbeiten lassen](0043-agenten-abschotten.md) |
| 0044 | [Fertiges Produkt per Klick veröffentlichen](0044-veroeffentlichen-per-klick.md) |
| 0045 | [Commits nach den Regeln des Repositorys](0045-commits-nach-den-regeln-des-repositorys.md) |
| 0046 | [Fremde Texte als Daten behandeln](0046-fremde-texte-als-daten.md) |
| 0047 | [Sperrdateien aller Paketmanager lesen, Ungeprüftes nennen](0047-sperrdateien-aller-paketmanager.md) |
| 0048 | [OpenCode 1 und 2 sicher anbinden](0048-opencode-1-und-2-sicher-anbinden.md) |
| 0049 | [Budget als Bremse vor jedem Agentenstart](0049-budget-bremst-jeden-agentenstart.md) |
| 0050 | [Zeitlimit und Anhalten für jeden Lauf](0050-zeitlimit-und-anhalten.md) |
| 0051 | [Projekte vor dem ersten Agentenstart freigeben](0051-vertrauenspruefung-fuer-projekte.md) |
| 0052 | [Neue Pakete prüfen und eine Wartefrist einhalten](0052-neue-pakete-pruefen-und-wartefrist.md) |
| 0053 | [Fremdenblick vor dem Veröffentlichen](0053-fremdenblick.md) |
| 0054 | [Windows-Signierung für ein Open-Source-Projekt aus der EU](0054-windows-signierung.md) |
| 0055 | [Fehlerbericht ohne Telemetrie](0055-fehlerbericht-ohne-telemetrie.md) |
| 0056 | [Jede Änderung unter Windows und macOS prüfen](0056-windows-und-macos-bei-jeder-aenderung.md) |
| 0057 | [Eigene Modelle vor dem Einsatz prüfen](0057-eigene-modelle-pruefen.md) |
| 0059 | [Verträglichkeit mit Agentenversionen überwachen](0059-vertraeglichkeitswaechter.md) |
| 0060 | [Listen der Git-Dienste vollständig laden](0060-dienst-listen-vollstaendig.md) |
| 0061 | [Programme aus npm unter Windows ohne `cmd.exe` starten](0061-programme-aus-npm-unter-windows.md) |
| 0062 | [Posteingang „Wartet auf dich“ über alle Projekte](0062-posteingang.md) |
| 0063 | [Fertige Produkte im echten Browser vorführen](0063-probelauf-im-browser.md) |
| 0064 | [Bausteine „Daten“ und „Anmeldung“ ohne Cloud-Konto](0064-bausteine-daten-und-anmeldung.md) |
| 0065 | [Bilder und Dateien an Aufträge anhängen](0065-anhaenge-an-auftraegen.md) |
| 0066 | [Verlauf durchsuchen, aufräumen und übernehmen](0066-verlauf-durchsuchen-und-aufraeumen.md) |
| 0067 | [Claude Code mit eigenem Modell führt Befehle hinter der Abschottung aus](0067-claude-code-mit-eigenem-modell.md) |
| 0068 | [Lokales Modell in einem Schritt einrichten](0068-lokales-modell-in-einem-schritt.md) |
| 0069 | [Code, Daten und Plan gemeinsam zurücksetzen](0069-code-daten-und-plan-gemeinsam-zuruecksetzen.md) |
| 0070 | [Nachsteuern, während der Agent arbeitet](0070-nachsteuern-waehrend-der-arbeit.md) |
| 0071 | [Produkte per Klick in der Vorschau ändern](0071-aendern-per-klick.md) |
| 0072 | [Gebaute Produkte auf Bedienbarkeit messen](0072-bedienbarkeit-messen.md) |
| 0073 | [Wächter für veröffentlichte Produkte](0073-waechter-fuer-veroeffentlichte-produkte.md) |
| 0074 | [Diktieren auf dem Gerät](0074-diktieren-auf-dem-geraet.md) |
| 0075 | [Zurück und abzweigen in jeder Sitzung](0075-zurueck-und-abzweigen-in-sitzungen.md) |
| 0076 | [Arbeitskopien sofort startklar](0076-arbeitskopien-sofort-startklar.md) |
| 0077 | [Eigene Automationen in Klartext](0077-eigene-automationen-in-klartext.md) |
| 0078 | [Begleiter 2: unterwegs nachfragen, ansehen, abnehmen](0078-begleiter-nachfragen-und-verlauf.md) |
| 0079 | [Unterbrochene Arbeit fortsetzen](0079-unterbrochene-arbeit-fortsetzen.md) |
| 0080 | [Einblick in die Geschichte und geführte Fehlersuche](0080-einblick-in-die-geschichte.md) |
| 0081 | [Konten und Abo-Regeln je Agent](0081-konten-und-abo-regeln-je-agent.md) |
| 0082 | [Rückfragen von Kimi Code und OpenCode über ACP](0082-rueckfragen-ueber-acp.md) |
| 0083 | [Prüfen, ob Tests wirklich etwas testen](0083-pruefen-ob-tests-etwas-testen.md) |
| 0084 | [Vier weitere Paketwelten und ein Autopilot auf dem neuesten Stand](0084-vier-weitere-paketwelten.md) |
| 0085 | [Kernwege Ende zu Ende, ohne Maus](0085-kernwege-ende-zu-ende.md) |
| 0086 | [Rückfragen auch von Codex, Qwen Code und Gemini CLI](0086-rueckfragen-aller-agenten.md) |
| 0087 | [Große Pull Requests vollständig und auf Wunsch doppelt prüfen](0087-grosse-pull-requests-vollstaendig-pruefen.md) |
| 0088 | [Gespräche in Pull Requests abarbeiten](0088-gespraeche-in-pull-requests.md) |
| 0089 | [Meldungen des Kerns übersetzen](0089-meldungen-des-kerns-uebersetzen.md) |
| 0090 | [Voller Schutz unter Windows und erlaubte Ziele im Netz](0090-abschottung-windows-und-netzregeln.md) |
| 0091 | [Große Versionssprünge geführt umstellen](0091-grosse-versionsspruenge-gefuehrt-umstellen.md) |
| 0092 | [Ablaufplan für Schwachstellen, Nachweise je Release](0092-schwachstellen-und-nachweise.md) |
| 0093 | [Antigravity CLI und ein Ausweg für private Gemini-Konten](0093-antigravity-und-gemini-umstieg.md) |
| 0094 | [Begleiter-App für die Stores vorbereiten](0094-begleiter-in-die-stores.md) |
| 0095 | [Pakete in Arbeitskopien vor den Prüfungen einspielen](0095-pakete-in-arbeitskopien.md) |
| 0096 | [Versionierte Dateien immer lesen](0096-versioniertes-immer-lesen.md) |
| 0097 | [Updates signieren, getrennt vom Bauen](0097-signieren-getrennt-vom-bauen.md) |
| 0098 | [Wer Branches wechselt, hat den Projektordner für sich](0098-ein-ordner-ein-schreiber.md) |
| 0099 | [Nach einem Neustart steht da, was unterbrochen wurde](0099-unterbrochenes-nach-dem-neustart.md) |
| 0100 | [Nur Git schreibt den Index](0100-nur-git-schreibt-den-index.md) |
| 0101 | [Arbeitskopien und Handy richten sich nach dem wirklichen Stand](0101-arbeitskopien-und-handy-gleichen-sich-ab.md) |
| 0102 | [Übrig gebliebene Konfliktzeichen halten das Übernehmen an](0102-konfliktzeichen-vor-dem-uebernehmen.md) |
| 0103 | [Pausen und wartende Produkte stehen sofort am Handy](0103-pausen-und-wartendes-sofort-am-handy.md) |
| 0104 | [DEVwerft installiert Git, Node.js und den Agenten selbst](0104-vom-leeren-rechner-zum-agenten.md) |
| 0105 | [Alte Daten überstehen jedes Update, beschädigte Dateien sperren nichts](0105-alte-daten-und-beschaedigte-dateien.md) |
| 0106 | [Kernwege und fertige Pakete unter Windows und macOS prüfen](0106-kernwege-und-pakete-unter-windows.md) |
| 0107 | [Auswahlfragen lassen sich einfach erklären](0107-auswahlfragen-einfach-erklaeren.md) |
| 0108 | [Produkte gemeinsam benutzen, neue Konten nur mit Einladung](0108-gemeinsam-benutzen.md) |
| 0109 | [Produkte aufs eigene Handy holen](0109-produkte-aufs-eigene-handy.md) |
| 0110 | [Eine Projektleitung verteilt Arbeit an Pins, die sich nicht in die Quere kommen](0110-projektleitung-mit-threads.md) |
| 0111 | [Dauer und Kosten vorab zeigen, mit einer Grenze je Produkt](0111-kosten-und-dauer-vorab.md) |
| 0112 | [Festgefahrene Schritte anders angehen statt noch einmal gleich](0112-festgefahrene-schritte.md) |
| 0113 | [Gemini darf Baudateien schreiben, und ein neues Produkt braucht einen Testlauf](0113-gemini-baudateien-und-testlauf.md) |
| 0114 | [Lücken in Paketen erst selbst schließen, und ein Ausweg um einen Fehler in npm 10](0114-luecken-selbst-schliessen.md) |
| 0115 | [Die Seitenleiste fasst Bereiche in Einträgen mit Reitern zusammen](0115-seitenleiste-mit-reitern.md) |
| 0116 | [Der Rechner bleibt wach, solange Agenten arbeiten](0116-rechner-wach-halten.md) |
| 0117 | [Pins machen nach einer Nutzungsgrenze von selbst weiter](0117-pins-nach-nutzungsgrenze.md) |
| 0118 | [DEVwerft erneuert, was es selbst installiert hat](0118-eigene-werkzeuge-erneuern.md) |
| 0119 | [Veröffentlichte Seiten öffnen sich auch ohne Internet](0119-seiten-ohne-internet.md) |
| 0120 | [An der Nutzungsgrenze baut ein anderer Agent weiter](0120-ersatzagent-an-der-nutzungsgrenze.md) |
| 0121 | [Automationen in einem Satz anlegen](0121-automationen-in-eigenen-worten.md) |
| 0122 | [Produkte lesen Tabellen aus Excel ein und geben sie wieder aus](0122-tabellen-einlesen-und-ausgeben.md) |
| 0123 | [Zufällige Testfehler von echten trennen](0123-zufaellige-testfehler.md) |
| 0124 | [Geprüfte Updates selbst zusammenführen](0124-gepruefte-updates-selbst-zusammenfuehren.md) |
| 0125 | [Bestandene Klickwege bleiben als Tests im Projekt](0125-klickwege-als-dauerhafte-tests.md) |
| 0126 | [Neue Produkte vom Handy beginnen](0126-neues-produkt-vom-handy.md) |
| 0127 | [Angefangenes aus Baukästen übernehmen: eigene Kopie, erst prüfen, dann weiterbauen](0127-angefangenes-aus-baukaesten.md) |
| 0128 | [Ein Pflegebericht in einfachen Worten](0128-pflegebericht.md) |
| 0129 | [Zugangsschlüssel nennt der Agent, bekommt aber nur das laufende Produkt](0129-zugangsschluessel.md) |
| 0130 | [Stände benennen und samt Daten festhalten](0130-staende-benennen-und-merken.md) |
| 0131 | [Lizenzen der Pakete zeigen und Lizenztexte mitliefern](0131-lizenzen-der-pakete.md) |
| 0132 | [Sicherung vorschlagen, mit Passwort schützen und den Rückweg proben](0132-sicherung-schuetzen-und-proben.md) |
| 0133 | [Produkte mit Daten am eigenen Handy ausprobieren](0133-produkte-mit-daten-am-handy.md) |
| 0134 | [Einträge eines Produkts ansehen und berichtigen](0134-eintraege-ansehen-und-berichtigen.md) |
| 0135 | [Beispielideen, und Fragen nur bei vagen Ideen](0135-beispielideen-und-rueckfragen.md) |
| 0136 | [Nach dem Veröffentlichen online nachsehen, notfalls zurück](0136-nach-dem-veroeffentlichen-nachsehen.md) |
| 0137 | [Einfache Schritte darf ein kleineres Modell bauen](0137-modell-passend-zum-schritt.md) |
| 0138 | [Ungewollte Änderungen am Aussehen bemerken](0138-aussehen-vergleichen.md) |
| 0139 | [Neue Auslöser für Automationen](0139-neue-ausloeser-fuer-automationen.md) |
| 0140 | [Produkte erinnern, und E-Mails gehen nur vom Server hinaus](0140-e-mails-und-erinnerungen.md) |
| 0141 | [Große Umstellungen in „Mein Produkt“](0141-grosse-umstellungen-im-produkt.md) |
| 0142 | [Verratene Schlüssel bleiben offen, bis der alte gesperrt ist](0142-verratene-schluessel.md) |
| 0143 | [Rechte in Gruppen und gesperrte Konten](0143-rechte-in-gruppen-und-kontosperre.md) |
| 0144 | [Wächter und Pins am Handy](0144-waechter-und-pins-am-handy.md) |
| 0145 | [Produkte kopieren und als Vorlage nutzen](0145-produkte-kopieren.md) |
| 0146 | [Vorlieben über Produkte hinweg, gemerkt nur nach einem Ja](0146-vorlieben-ueber-produkte.md) |
| 0147 | [Ein Wochenüberblick über alle Projekte](0147-wochenueberblick.md) |
| 0148 | [Speicherplatz zeigen und aufräumen](0148-speicherplatz-aufraeumen.md) |
| 0149 | [„Heute Nacht bauen“ und feste Arbeitszeiten](0149-heute-nacht-bauen.md) |
| 0150 | [Fehler im Betrieb selbst reparieren](0150-fehler-im-betrieb-reparieren.md) |
| 0151 | [Eine Fassung erst als Entwurf zeigen, dann genau sie übernehmen](0151-entwurf-zeigen.md) |
| 0155 | [Ladezeit und Größe der Startseite messen](0155-ladezeit-und-groesse.md) |
| 0152 | [Automationen beginnen nach einer Nutzungsgrenze einmal neu](0152-automationen-nach-nutzungsgrenze.md) |
| 0153 | [Fotos und Dateien in Produkten](0153-fotos-und-dateien.md) |
| 0154 | [Rückmeldungen der Nutzer werden Wünsche](0154-rueckmeldungen-werden-wuensche.md) |
| 0157 | [Umstellungen nach einem Neustart fortsetzen](0157-umstellung-nach-neustart-fortsetzen.md) |
| 0159 | [Automationen aus Wiederholungen vorschlagen](0159-automationen-aus-wiederholungen.md) |
| 0158 | [Vorschau beim Teilen und Verweise ins Leere](0158-vorschau-beim-teilen.md) |
| 0156 | [Sammel-Updates bei roter CI zerlegen und frisch halten](0156-sammel-updates-zerlegen.md) |
| 0160 | [Neue Versionen vorbereiten, sobald es sich lohnt](0160-neue-versionen-vorbereiten.md) |
| 0161 | [Code in kleinen Schritten gesund halten](0161-codegesundheit.md) |
| 0162 | [Sicherheitslücken in der Fassung im Netz schließen](0162-luecken-in-der-fassung-im-netz.md) |
| 0163 | [Produkte per Klick auf den eigenen Server](0163-eigener-server.md) |
| 0164 | [Kleiner Wächter auf dem eigenen Server](0164-waechter-auf-dem-eigenen-server.md) |
| 0165 | [Einträge mitnehmen und auf dem eigenen Server sichern](0165-eintraege-mitnehmen-und-sichern.md) |
