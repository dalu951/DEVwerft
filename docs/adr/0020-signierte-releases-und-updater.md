# ADR-0020: Signierte Releases und Auto-Update

- **Status:** angenommen (2026-12-19), Windows-Empfehlung ersetzt durch [ADR-0054](0054-windows-signierung.md), Ablauf im Workflow geändert durch [ADR-0097](0097-signieren-getrennt-vom-bauen.md)
- **Kontext:** Bisher gab es nur CI-Prüfungen, keine installierbaren Pakete. Unsignierte Pakete
  lösen Warnungen von SmartScreen (Windows) und Gatekeeper (macOS) aus, und ohne Updater muss
  jede neue Version von Hand geladen werden. Schlüssel und Zertifikate hat nur der Betreiber,
  sie dürfen nie ins Repo (AGENTS.md, Regel 6).
- **Entscheidung:**
  - **Release-Workflow** `.github/workflows/release.yml` baut bei einem Tag `v*` mit
    `tauri-apps/tauri-action@v1` für macOS (Universal), Windows (NSIS und MSI) und Linux
    (AppImage, .deb, .rpm). Er legt das GitHub-Release als Entwurf an (oder nutzt eines, das die
    Repo-Pflege schon angelegt hat), lädt alle Pakete und die `latest.json` hoch und
    veröffentlicht den Entwurf erst, wenn alle drei Plattformen fertig sind. Bei Pull Requests,
    die den Workflow ändern, läuft er als Probelauf nur für Linux (macOS- und Windows-Minuten kosten in privaten Repos ein Vielfaches), von Hand mit `dry_run` als Probelauf für alle drei Plattformen.
  - **Signierung nur über Secrets.** `scripts/release-config.mjs` liest, welche Secrets da sind,
    und schreibt daraus eine Zusatzkonfiguration für `tauri build --config`. Fehlt etwas, wird
    trotzdem gebaut (macOS ad-hoc, Windows unsigniert, ohne Updater), und die Zusammenfassung des
    Laufs sagt, was fehlt. Windows unterstützt Azure Artifact Signing (empfohlen, da neue
    OV-Zertifikate nicht mehr als .pfx exportierbar sind) und alternativ ein .pfx-Zertifikat.
    macOS wird mit einem Developer-ID-Zertifikat signiert und mit einem App-Store-Connect-API-
    Schlüssel notarisiert. Der Tag muss zur Version in `src-tauri/tauri.conf.json` passen.
  - **Updater nur im Release-Build.** Der öffentliche Schlüssel und die Adresse der
    `latest.json` kommen erst in der Pipeline in die Konfiguration. Die App registriert das
    Updater-Plugin nur, wenn ein Schlüssel eingetragen ist; Entwicklungs- und eigene Builds
    suchen also nie nach Updates. `requireSignedVersion` ist an: Die Signatur muss die
    angekündigte Version tragen, sonst wird nichts installiert (Schutz vor einer manipulierten
    `latest.json`, die eine alte, echt signierte Version unterschiebt).
  - **Bedienung:** Die Seitenleiste zeigt unten die Version, „Nach Updates suchen“ und den
    Schalter „automatisch“. Die automatische Suche läuft kurz nach dem Start und dann alle sechs
    Stunden. Ein gefundenes Update erscheint als Karte mit „Installieren“ und „Später“; „Später“
    blendet diese Version für die automatische Suche aus. Installieren lädt mit Fortschritt,
    prüft die Signatur, installiert und startet neu. Die Logik liegt in Rust (`updates_check`,
    `updates_progress`, `updates_install`), daher braucht die Oberfläche keine zusätzliche
    Capability.
  - **Privates Quell-Repo:** Release-Assets privater Repos sind ohne Anmeldung nicht abrufbar.
    Mit der Variable `RELEASE_REPO` (z. B. ein öffentliches `devwerft-releases`) und dem Secret
    `RELEASE_TOKEN` landen die Releases dort; `UPDATER_ENDPOINT` erlaubt eine eigene Adresse.
  - **iOS:** `.github/workflows/ios-release.yml` baut den Begleiter von Hand signiert
    (automatische Signierung mit demselben API-Schlüssel) und lädt ihn zu TestFlight hoch. Die
    Build-Nummer ist die Laufnummer des Workflows.
- **Datenschutz:** Die Update-Suche ruft nur die `latest.json` beim gewählten Release-Ort ab
  und schickt dabei nichts außer der üblichen HTTP-Anfrage. Sie lässt sich abschalten.
- **Folgen:** Ein Release ist ein Tag. Die Liste der Secrets steht in `docs/release.md`. Der
  private Updater-Schlüssel darf nie verloren gehen, sonst können bestehende Installationen keine
  Updates mehr annehmen.
