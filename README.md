<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/devwerft-logo-dark.svg">
    <img src="docs/brand/devwerft-logo-light.svg" alt="DEVwerft" width="560">
  </picture>
</h1>

> Die Werft für deine Repos: ein natives Entwickler-Cockpit rund um
> [Everything Claude Code (ECC)](https://github.com/affaan-m/ECC).

Du sagst, was du haben möchtest. DEVwerft plant, lässt vorhandene Coding-Agenten bauen, prüft das
Ergebnis und pflegt es danach. Für Windows, macOS und Linux, kostenlos und quelloffen, ohne Konto
und ohne Telemetrie.

![Die Übersicht eines Projekts in DEVwerft](docs/handbuch/bilder/de-uebersicht.png)

- **Herunterladen:** [Release-Seite](https://github.com/dalu951/devwerft/releases)
- **Handbuch:** [Deutsch](docs/handbuch/de/01-start.md) · [English](docs/handbuch/en/01-start.md), auch in der App unter „Handbuch“
- **Mitmachen:** [CONTRIBUTING.md](CONTRIBUTING.md) · **Sicherheitslücke melden:** [SECURITY.md](SECURITY.md)
- **Echtheit prüfen:** [Nachweise je Version](docs/nachweise.md) (ab 0.1.3)
- **Signierung:** [Code signing policy](docs/code-signing-policy.md)

*In English: DEVwerft is a desktop app that turns ideas into finished, maintained software using the
coding agents you already have. The app and the [handbook](docs/handbuch/en/01-start.md) are available in English.*

## Entwickeln

Voraussetzungen: Rust (stable), Node.js 22+, die [Tauri-Systemvoraussetzungen](https://tauri.app/start/prerequisites/)
und für die Spracherkennung CMake, einen C++-Compiler und unter Linux `libasound2-dev`.

```bash
npm ci
npm run tauri dev      # Desktop-App starten
cargo test --workspace # Rust-Tests (Kern, Link, Desktop, Mobile)
npm run check          # Typprüfung der Oberfläche
npm test               # Frontend-Tests (Vitest)
```

**Mit einem Coding-Agenten arbeiten:** [`AGENTS.md`](AGENTS.md) erklärt jedem Agenten und Modell
Aufbau, Befehle und Regeln. Claude Code und Gemini CLI finden sie über `CLAUDE.md` und
`GEMINI.md`. Die Landkarte der Module steht in [`docs/architektur.md`](docs/architektur.md).

| Ordner | Inhalt |
|---|---|
| `crates/devwerft-core` | Rust-Kern (ECC-Manager, Git, Harnesses, Feature-Ablauf, Roadmap, Ideen, Repo-Pflege, Lernen, Evals, Vorlagen, Verlauf/Budgets, MCP, Modelle, Git-Dienste) |
| `crates/devwerft-link` | Kopplung Desktop ↔ Handy per iroh (QUIC, QR-Ticket, Opt-in-Fernsteuerung, eigenes Relay) |
| `crates/devwerft-speech` | Diktieren auf dem Gerät: Aufnahme im Arbeitsspeicher, Erkennung mit whisper.cpp |
| `src-tauri` | Tauri-App, verbindet Kern und Oberfläche |
| `mobile/src-tauri` | Mobile-Begleiter für iOS und Android (Oberfläche: `src/routes/begleiter`) |
| `src` | Oberfläche in Svelte 5 (zweisprachig DE/EN, Hell/Dunkel/System) |
| `docs` | [Architektur](docs/architektur.md), [Entscheidungen (ADRs)](docs/adr/README.md), [Releases](docs/release.md), [Handbuch](docs/handbuch/README.md) |

### Mobile-Begleiter

```bash
cd mobile
npx tauri dev                      # Begleiter als Fenster auf dem Desktop
npx tauri android init && npx tauri android dev   # Android (SDK + NDK nötig)
npx tauri ios init && ../scripts/ios-prepare.sh && npx tauri ios dev  # iOS (macOS + Xcode nötig)
```

Die CI baut bei Änderungen eine Debug-APK (Workflow „Mobile“), iOS auf Anforderung. Signierte Android-Pakete baut der Workflow
„Android-Release“. Was App Store und Google Play verlangen, steht in [docs/begleiter/store.md](docs/begleiter/store.md). Ohne
gekoppelten Rechner zeigt „Ohne Rechner ausprobieren“ alle Funktionen.

## Enthaltene Bereiche

- **Mein Produkt:** Von der Idee in eigenen Worten zum fertigen Produkt: DEVwerft plant, baut, prüft und pflegt von selbst, mit gesicherten Ständen für Code, Daten und Plan, die du benennen und dir merken kannst, und einer einfachen Ansicht für Einsteiger. Auch Angefangenes aus Lovable, Bolt, Base44 oder Firebase Studio geht hier weiter, als ZIP-Datei, Ordner oder Git-Adresse. Vor dem Bauen nennt es Dauer und Kosten als Spanne und hält auf Wunsch an einer Grenze an. Auf Wunsch baut es erst nachts oder nur zu festen Zeiten. Du siehst, welcher Teil der Arbeit wie viel gebraucht hat, und kannst einfache Schritte einem kleineren Modell geben. Ist das Kontingent deines Agenten aufgebraucht, baut ein anderer weiter, wenn du es erlaubst. Am Ende benutzt es jede Funktion im echten Browser und zeigt dir Bilder davon. Dabei misst es auch, ob alle Menschen es bedienen können, und bessert nach. Danach steht im Pflegebericht in einfachen Worten, was geprüft, erneuert und noch offen ist. Höchstens einmal im Monat schlägt es einen größeren Umbau auf eine neue Hauptversion vor, stellt in einer Kopie um und übernimmt nur, was danach noch in jedem Klickweg klappt. Einträge in der eigenen Datenbank siehst und berichtigst du selbst, mit Kopie davor. Braucht das Produkt Zugangsschlüssel für fremde Dienste, trägst du sie in der App ein, und der Agent sieht sie nie. Ein fertiges Produkt kopierst du als Vorlage für das nächste, ohne Einträge und Schlüssel.
- **Vom leeren Rechner zur ersten Idee:** Fehlen Git, Node.js oder ein Agent, installiert DEVwerft sie auf Klick, ohne Administratorrechte und ohne Neustart, und meldet dich beim Anbieter an. Vorher steht dabei, welches Konto du brauchst oder wie es ohne Konto geht.
- **Deine Vorlieben:** Wünschst du dir in zwei Produkten dasselbe, etwa große Schrift, fragt DEVwerft, ob es sich das für neue Produkte merken soll. Je Produkt abschaltbar, nur auf deinem Rechner.
- **Ändern per Klick:** Im fertigen Produkt auf eine Stelle klicken, Wünsche anheften und gesammelt abschicken; der Agent bekommt Bild, Stelle und Fundort im Code. Texte, Farben, Ecken und Schrift änderst du direkt, ohne Agent und ohne Kosten.
- **Wartet auf dich:** Fragen, Freigaben, rote CI, geprüfte Pull Requests und Ergebnisse aus allen Projekten an einem Ort, mit Schlummern und Mitteilungen; auf Wunsch ein Hinweis ohne Inhalt aufs Handy über ntfy. Ab Montag steht dort ein Überblick über die Woche davor.
- **Fremdenblick:** Vor dem Veröffentlichen nachsehen, ob Unbekannte oder ein zweiter Nutzer an die Daten kommen (Zeilenrechte bei Supabase, Adressen des eigenen Servers, Dateien mit Personendaten). Produkte aus den Bausteinen startet DEVwerft selbst und probiert sie mit Testkonten aus, innerhalb und außerhalb einer Gruppe und mit jedem Recht. Offenes geht nur nach ausdrücklicher Bestätigung online.
- **Bausteine „Daten“ und „Anmeldung“:** Web-Apps mit eigener SQLite-Datenbank und Konten, geteilten Einträgen in Gruppen, Rechten je Mitglied, Kontosperre, Einladungslinks, Erinnerungen (auf dem eigenen Server auch per E-Mail), Fotos und Dateien an Einträgen (Fotos ohne Aufnahmeort) und Tabellen aus und für Excel (CSV), ohne Internet, ohne fremde Pakete und ohne Cloud-Konto startbar (Node.js ab 22.13); mit Anmeldung auch als Paket für den eigenen Server.
- **Veröffentlichen per Klick:** Das fertige Produkt nach ausdrücklichem Okay online stellen, im eigenen Netlify-Konto, auf dem eigenen Webspace (SFTP) oder als Ordner zum Selbst-Hochladen; Produkte mit Anmeldung auf dem eigenen Linux-Server, samt Docker, https, geprüftem Wechsel, täglichen Kopien der Einträge und Zurückholen; auf Wunsch erst als Entwurf mit eigenem Link zeigen; mit Vorschau beim Teilen und Hinweis auf Verweise ins Leere; frühere Fassungen zurückholen und jederzeit offline nehmen.
- **Neues Produkt vom Handy:** Unterwegs eine Idee aufschreiben oder einsprechen, bis zu drei Fotos anhängen und abschicken. Der Rechner malt das Bild vom Produkt und baut erst nach deiner Bestätigung.
- **Läuft alles?** Die Begleiter-App zeigt, ob veröffentlichte Produkte laufen und welche Pins eine Frage haben. Antworten, anhalten und fortsetzen geht von unterwegs, immer in der vorsichtigen Stufe.
- **Aufs eigene Handy:** Das Produkt per QR-Code für 30 Minuten im Heimnetz am Handy ansehen, auch mit eigener Datenbank: für genau ein Gerät, leer oder mit einer Kopie der Einträge. Veröffentlichte Produkte bringen Name und Symbol mit, lassen sich wie eine App auf den Startbildschirm legen und öffnen sich nach dem ersten Besuch auch ohne Internet.
- **Sicher auch im Netz:** DEVwerft vergleicht die Fassung, die online steht, zweimal am Tag mit der Liste bekannter Sicherheitslücken. Die geprüfte Korrektur wartet mit einem Knopf unter „Wartet auf dich“, auf Wunsch geht sie je Produkt ohne Nachfrage online.
- **Läuft es noch?** Veröffentlichte Produkte werden beobachtet, solange DEVwerft läuft: Erreichbarkeit, Zertifikat, auf Wunsch die Domain und Fehler im Betrieb. Störungen stehen mit Ursache und Hilfe unter „Wartet auf dich“. Fehler im Programm stellt der Agent mit einem Test nach und behebt sie, auf Wunsch von selbst. Online geht die Korrektur erst mit deinem Klick. Auf dem eigenen Server passt auf Wunsch ein kleiner Wächter auf, auch wenn dein Rechner aus ist: Er startet ein hängendes Produkt einmal neu und schreibt dir. Was Menschen im Produkt unter „Etwas stimmt nicht“ melden, wird mit einem Klick zum Wunsch.
- **Projekt-Zentrale & Cockpit:** Mehrere Projekte verwalten, Projektwechsel, Startseite mit Git-Stand, Roadmap-Fortschritt, Ideen, laufenden Agenten, offenen PRs, CI-Status und Pflege-Hinweisen; Multi-Projekt-Überblick per Modal.
- **Sitzungen, Forschung & Feature-Ablauf:** Geführte Abläufe (optional mit vorgeschalteter Implementierungsforschung → Plan → Branch → TDD → Review → Verify → PR), direkt aus einem Issue heraus, freie Sitzungen mit Live-Rückfragen aller Agenten und Erklärungen in einfachen Worten, Nachsteuern während der Agent arbeitet, Zurückgehen und Abzweigen vor jedem Auftrag, Fortsetzen nach Nutzungsgrenze oder Neustart ohne Wiederholung, parallele Agenten in startklaren Arbeitskopien (Einrichtungsbefehl, `.env`, eigener Port, Basis-Branch, Speicherplatz) sowie Budgets & CSV-Export.
- **Der Rechner bleibt wach,** solange Agenten arbeiten oder ein Bau vorgemerkt ist. Der Bildschirm darf ausgehen, auf Akku ist die Sperre aus, und abschalten lässt sie sich auch.
- **Verlauf:** Alle Sitzungen und Abläufe im Volltext durchsuchen, Arbeit aus dem Terminal übernehmen, an einen anderen Agenten übergeben und Altes über einen Papierkorb aufräumen.
- **Projektleitung mit Pins:** Du sprichst mit einer Leitung, sie verteilt die Arbeit an bis zu zehn Pins zugleich. Jeder arbeitet in eigener Kopie, wird geprüft, bessert nach und wird übernommen. Zwei Pins bearbeiten nie dieselbe Datei. Nach einer Nutzungsgrenze machen sie von selbst weiter. Berechtigungen legst du je Projekt fest, und es geht mit jedem unterstützten Agenten.
- **Bilder & Dateien anhängen:** Bildschirmfotos einfügen, Dateien hineinziehen oder auswählen, in Sitzungen, Abläufen und „Mein Produkt“. Anhänge bleiben außerhalb des Projekts, und bei reinen Textmodellen kommt der Hinweis vor dem Start.
- **Änderungen prüfen & Terminal:** Abschnittsweises Review von Agenten-Änderungen (Annehmen, Ablehnen mit Rückgängig, Zeilenkommentare als Agent-Rückmeldung) sowie eingebautes Terminal (PTY) mit erkannten Projektaufgaben und Dev-Server-Vorschau.
- **Dateien & Editor:** CodeMirror-Editor mit Schnellsuche, Suchen & Ersetzen, Markdown-/Bildvorschau und Live-Einstellungen.
- **Roadmap & Ideen:** Termin- und Prognoseplanung, Bearbeiten mit Rückgängig, Ideen-Suche mit Übernahme in die Roadmap.
- **Sicherung & Spiegel:** Projekte werden automatisch gesichert, auch noch nicht committete Änderungen. Jeder Stand lässt sich in einen neuen Ordner zurückholen, und einmal im Monat probt DEVwerft genau das von selbst. Nach dem ersten fertigen Produkt schlägt es ein anderes Laufwerk vor, auf Wunsch mit Passwort verschlüsselt. Auf Wunsch hält DEVwerft Kopien bei weiteren Git-Diensten aktuell und nimmt Projektliste und Einstellungen auf einen neuen Rechner mit.
- **Speicherplatz:** Zeigt, was DEVwerft auf der Festplatte belegt, löscht alte Pakete in ruhenden Arbeitskopien von selbst und alles andere nur auf Klick. Wird der Platz knapp, warnt es vor dem Bauen.
- **Wandelbares Design:** Aussehen der gebauten Software per Stil, Farbe und Schrift wählen, live ansehen und jederzeit wechseln oder zurückholen; Lesbarkeit und Dunkelmodus entstehen automatisch, Agenten halten sich an dieselben Design-Variablen.
- **Git & Git-Dienste:** Status, Diff, Stage, Commit/Amend, Stash, Verwerfen, Branches, Cherry-Pick, Sync/Konflikthilfe sowie GitHub, GitLab, Gitea/Forgejo, Bitbucket (Cloud & Server) und Azure DevOps.
- **Git-Einblick:** Verlauf mit allen Zweigen, auch bei zehntausenden Commits flüssig, Herkunft jeder Zeile im Editor, Verlauf je Datei über Umbenennungen hinweg. Die geführte Fehlersuche findet den Commit, seit dem ein Fehler auftritt, und dein Agent erklärt ihn.
- **Testen die Tests etwas?** Gelöschte, übersprungene und nie gelaufene Tests fallen ohne Modell auf. Auf Wunsch kommen kleine Fehler in eine Kopie des Projekts, und was kein Test bemerkt, geht als Auftrag an den Agenten zurück.
- **Repo-Pflege:** Branch-Aufräumarbeiten, Abhängigkeiten, CI-/Sicherheits-Wächter, der zufällige Testfehler per Neustart von echten trennt, PR-Reviews (auch sehr große, auf Wunsch mit zwei Agenten) mit Kommentaren an der Zeile, Abarbeiten von PR-Kommentaren mit Freigabe, Releases und Issue-Triage; auf Wunsch per Autopilot nach Zeitplan im Hintergrund, der bei roter CI das störende Paket findet und den Rest durchbringt und geprüfte kleine Updates auch selbst zusammenführt, wenn du es erlaubst. Lohnt sich eine neue Version, liegt sie samt Änderungsliste als Vorschlag bereit, veröffentlichen kannst nur du. Sichere Updates gibt es für Rust, JavaScript, Go, Python, PHP und Ruby. Die Codegesundheit zeigt lange Dateien, Doppeltes und Unbenutztes in JavaScript und TypeScript samt Verlauf. Einmal im Monat räumt ein Agent davon etwas Kleines auf, wenn du es einschaltest, und DEVwerft verwirft es, wenn der Code nicht messbar einfacher wird. Lizenzen der Pakete stehen nach Pflichten geordnet da. Schlüssel im Code findet DEVwerft auch in alten Commits und führt durch den Austausch, bis der alte gesperrt ist. Neue Hauptversionen stellt ein Agent geführt um, samt Anleitung, Prüfungen und Suche nach Resten.
- **Eigene Automationen:** Ein Satz wie „Jeden Montag um 8 die offenen Fragen zusammenfassen“ genügt; nach Zeitplan oder wenn etwas passiert, etwa bei einer Störung deines Produkts, einer neuen Version, einem neuen Issue oder nach einer anderen Automation, mit Budget, Freiheitsstufe und Probelauf; ohne Server, solange der Rechner läuft. Gibst du denselben Auftrag immer wieder, schlägt DEVwerft selbst eine Automation vor.
- **Agenten, Modelle & Werkzeuge:** ECC-treue Einrichtung und Skill-Verwaltung (global und projektbezogen), Lernschleife mit `AGENTS.md`-Regel-Editor, MCP-Server (Schlüsselbund), lokale Modelle auf einen Klick, eigene Modell-Backends, Modell-Evals sowie Offline-Projektvorlagen. Neue Projekte bekommen eine `AGENTS.md`, die jeder Agent versteht. Unterstützt: Claude Code, Codex, Kimi Code, OpenCode, Gemini CLI, Antigravity CLI und Qwen Code.
- **Konten geschützt:** DEVwerft erkennt je Agent, ob ein Abo oder ein API-Schlüssel dahintersteht, und kennt die Regeln der Anbieter mit Quelle und Datum. Verbietet ein Abo Läufe ohne Aufsicht, startet von selbst nichts, oder ein von dir gewähltes Modell springt ein.
- **Desktop, Releases & Mobile:** Windows, macOS, Linux (Releases & signaturgeprüftes Auto-Update über GitHub Releases) sowie Mobile-Begleiter (iOS/Android) mit Ende-zu-Ende-Verschlüsselung direkt zum eigenen Rechner: Unterhaltungen lesen, freigeben, dem Agenten weiterschreiben und „Mein Produkt“ mit Bildern abnehmen, Änderungen, Pull Requests und CI ansehen, jede Fähigkeit am Rechner abschaltbar.
- **Werkzeuge bleiben aktuell:** Git, Node.js, Claude Code und Codex, die DEVwerft installiert hat, erneuert es selbst, sobald nichts läuft. Läuft eine neue Fassung nicht, kommt die alte zurück. Eigene Programme bleiben unberührt.
- **Geprüfte Agentenversionen:** Die neuesten Versionen aller sieben Agenten werden täglich mit DEVwerft getestet. Die Einrichtung zeigt, ob deine Version geprüft ist.
- **Vertrauensprüfung für Projekte:** Bringt ein Projekt Hooks, MCP-Server, Plugins oder Skills mit oder ändert ein Pull sie, startet kein Agent, bis du sie gesehen und freigegeben hast.
- **Schutz vor versteckten Anweisungen:** Text in Issues, Pull Requests und CI-Protokollen, den beim Git-Dienst niemand sieht, geht nicht an den Agenten. DEVwerft zeigt dir, was dort stand.
- **Neue Pakete mit Vorsicht:** Aktualisierungen warten drei Tage, Sicherheitskorrekturen nicht. Fügt ein Agent ein Paket hinzu, das es nicht gibt, das gerade erst erschienen ist oder als Schadsoftware gemeldet wurde, hält DEVwerft an, bevor etwas davon in Prüfungen läuft.
- **Diktieren:** Aufträge sprechen statt tippen, auf Deutsch und Englisch. Die Erkennung läuft ohne Internet auf dem eigenen Rechner, die Aufnahme wird nie gespeichert.
- **Geschützter Rechner:** Agenten arbeiten abgeschottet und sehen nur das Projekt und ihre Werkzeuge, nicht deine Passwörter, Schlüssel oder andere Ordner. Unter Linux und macOS ohne Einrichtung, unter Windows nach einem Klick, überall ohne Docker. Auf Wunsch erreichen sie im Internet nur, was du erlaubst.
- **Fehlerbericht ohne Telemetrie:** Nach einem Absturz zeigt DEVwerft einen Bericht ohne Schlüssel, Aufträge und Ordner. Ob du ihn meldest, entscheidest du.
- **Deine Daten bleiben bei dir:** Kein zentraler Server, keine Telemetrie, Zugangsdaten nur im Schlüsselbund.

## Technik

Tauri 2 · Rust-Kern · Svelte 5 mit SvelteKit 3 · libgit2 (git2) · iroh. Begründungen in
[`docs/adr/`](docs/adr/README.md).

## Lizenz

[MIT](LICENSE). Eingebettet ist [axe-core](https://github.com/dequelabs/axe-core) unter [MPL-2.0](crates/devwerft-core/src/trial/axe/LICENSE).

## Logo

Logo und App-Icon liegen als SVG in [`docs/brand/`](docs/brand/). Die App-Icons in
`src-tauri/icons/` entstehen daraus mit `npx tauri icon docs/brand/devwerft-icon.svg`.
