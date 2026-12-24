# ADR-0090: Voller Schutz unter Windows und erlaubte Ziele im Netz

- **Status:** angenommen (2026-12-24), ergänzt ADR-0043
- **Kontext:** Seit ADR-0043 sehen Agenten unter Linux und macOS nur ihr Projekt. Zwei Lücken blieben:
  - Unter Windows konnte ein Agent jede Datei des Nutzers lesen und ändern, auch die Datenkopien der
    Zeitreise (ADR-0069). Installationsskripte von Paketen liefen ebenso frei.
  - Auf keinem System war das Netz begrenzt. Ein Agent, der auf eine versteckte Anweisung hereinfällt
    (ADR-0046), konnte den Inhalt des Projekts an jede Adresse schicken.
- **Vergleich für Windows:**

  | Weg | Dafür | Dagegen |
  |---|---|---|
  | WSL2 | starke Trennung, dieselben Regeln wie Linux | eigene Installation mit Neustart, Agenten und Anmeldungen müssten dort noch einmal eingerichtet werden, Projekte unter `C:\` sind langsam, Windows-Programme lassen sich so nicht bauen |
  | Container (Docker) | bekannt, austauschbar | dasselbe, dazu ein Dienst eines Dritten mit eigenen Lizenzregeln |
  | Windows-Sandbox | in Windows enthalten | nicht in der Home-Ausgabe, leer bei jedem Start |
  | AppContainer | ohne Administratorrechte, Netz eingebaut | Node bis Version 26 hängt darin beim Start von Kindprozessen, Git Bash läuft nicht zuverlässig |
  | Eingeschränktes Zugriffstoken allein | ohne Administratorrechte | Node bekommt keine Pipes, das Netz lässt sich nicht sperren |
  | **Eigene Konten** | Agenten, Anmeldungen und Werkzeuge des Nutzers bleiben, wo sie sind; die Firewall kann das Konto sperren | einmal Administratorrechte |

- **Entscheidung für Windows:**
  - **Zwei Konten je Nutzer,** `dw-…` mit offenem Netz und `dw-…-netz`, dessen Verbindungen nach
    draußen eine Firewallregel sperrt. Sie sind auf der Anmeldeseite nicht zu sehen. Das zufällige
    Kennwort liegt im Schlüsselbund. Eingerichtet wird unter „Einrichtung“, Windows fragt dabei einmal
    nach Administratorrechten. Bis dahin bleibt es bei „Teilweise geschützt“, und so steht es da.
  - **Zwei Prüfungen je Zugriff.** Dateirechte bekommt die Gruppe der Konten und dazu eine Kennung, die
    aus Pfad und Art des Zugriffs berechnet ist. Jeder Lauf trägt nur die Kennungen seiner eigenen
    Freigaben. Ein Agent erreicht so nicht, was für ein anderes Projekt freigegeben wurde.
  - **Die App startet sich dafür selbst** in drei Rollen: als Nutzer, als Konto und mit eingeschränkten
    Rechten. Deshalb steht `sandbox::play_role()` in `main` vor allem anderen. Alle Rollen hängen an
    einem Job-Objekt und enden mit ihm. Der Agent hat einen eigenen Arbeitsplatz ohne Zugriff auf
    Fenster und Zwischenablage. Ohne ihn gäbe Windows dem Agenten die Anmeldekennung des Nutzers mit.
  - **Git Bash bekommt je Lauf einen eigenen Platz** im App-Datenordner (`agenten-git`), als harte
    Verknüpfungen auf eine Kopie. Git-Hooks und mehrere Agenten brauchen sie, ihre Prozesse sprechen
    aber über benannte Objekte miteinander, die ein eingeschränkter Agent nicht anlegen darf. Der Name
    dieser Objekte hängt am Pfad von Git Bash. Die App legt sie deshalb je Platz vorab an, und zwei
    Agenten teilen sich nie dieselben.
  - **Rust-Pakete reicht die App weiter.** Windows verweigert Programmen mit eingeschränkten Rechten
    seine eigene Verschlüsselung (Schannel, „SEC_E_NO_CREDENTIALS“), auch wenn man ihnen fast alle
    Kennungen gibt. Cargo kennt dort keine andere. Ein kleiner Dienst in der App holt deshalb
    Verzeichnis und Pakete von crates.io, Cargo prüft weiter die Prüfsummen. Das reicht für `cargo update`
    und `cargo add`, nicht zum Übersetzen (siehe Grenzen). Git nimmt im Schutz OpenSSL.
- **Entscheidung für das Netz:**
  - **Je Projekt, von Haus aus offen.** Eingeschränkt erreicht ein Agent sein Modell, den Dienst seines
    Herstellers, die üblichen Paketverzeichnisse und was der Nutzer erlaubt: einen Namen, `*.name` oder
    beides mit Anschluss. Abgelehnte Ziele zeigt die App zum Erlauben an. Das gilt sofort, auch für
    laufende Agenten.
  - **Ein Filter in der App** nimmt HTTP und CONNECT an. Er entschlüsselt nichts, sieht also nur Namen,
    und schickt nichts weiter. Den eigenen Proxy des Nutzers benutzt er mit.
  - **Vorbei geht es nicht:** Unter Linux hat der Agent ein eigenes, leeres Netz, in das die App nur
    ihren Filter legt. Unter macOS sperrt Seatbelt alles außer dem eigenen Rechner, unter Windows die
    Firewall.
  - **Lieber nicht starten als offen starten:** Lässt sich die Regel nicht durchsetzen (Landlock, keine
    Einrichtung, abgeschaltete Firewall), startet der Agent nicht und die App sagt, warum.
- **Nachweis:** Ein Testagent darf auf allen drei Systemen eine Datei im Benutzerordner nicht lesen und
  eine nicht erlaubte Adresse nicht erreichen: `tests/sandbox.rs` unter Linux und macOS,
  `tests/sandbox_windows.rs` unter Windows. Letzterer legt Konten an und läuft deshalb nur mit
  `DEVWERFT_SCHUTZ_TEST=1`, so in der CI. Einmalig liefen unter Linux und Windows auch alle sechs echten
  Agenten gegen ein nachgestelltes Modell, mit und ohne Netzregeln: Jeder führte im Schutz einen Befehl
  aus, der die fremde Datei nicht lesen und die gesperrte Adresse nicht erreichen konnte.
- **Grenzen:**
  - Ein erlaubtes Ziel ist ein Weg nach draußen. Wer bei einem Paketverzeichnis veröffentlichen darf,
    könnte auch dorthin etwas schicken.
  - Unter macOS und Windows sind andere Dienste auf demselben Rechner erreichbar, etwa eine lokale
    Datenbank. Unter Linux nicht.
  - Unter Windows löst ein Systemdienst Namen auch für das gesperrte Konto auf. Über solche Anfragen
    ließen sich kleine Mengen verschicken.
  - Server, die die App selbst aufruft, etwa beim Probelauf unter Linux, behalten das offene Netz.
  - Projekte außerhalb des Benutzerordners, etwa unter `C:\dev`, kann unter Windows jedes Konto lesen,
    also auch ein Agent eines anderen Projekts. Ändern kann er sie nicht.
  - Echte Daten eines Produkts im Projekt (ADR-0069) sind unter Windows wie bei Landlock nicht
    verborgen, nur die Kopien davon.
  - Verschiebt der Nutzer eine Datei ins Projekt, behält sie unter Windows ihre alten Rechte. Der Agent
    kann sie dann womöglich nicht lesen.
  - Die erste Freigabe eines großen Ordners dauert unter Windows, bei Werkzeugen mit Hunderttausenden
    Dateien Minuten. Die App erledigt das bei der Einrichtung und beim Start im Hintergrund.
  - Andere Programme, die auf die Verschlüsselung von Windows bauen, erreichen dort keine
    `https`-Adressen: das `curl` von Windows, Webabrufe in PowerShell, NuGet und Verzeichnisse für
    Rust-Pakete neben crates.io. Node, Python und Go bringen eine eigene mit.
  - **Der Rust-Compiler und .NET laufen im Schutz unter Windows nicht.** Beide legen beim Start eine
    benannte Sperre an. Der Ordner dafür gehört der Anmeldung des Nutzers, andere Konten dürfen dort
    nichts anlegen, und ändern könnte das nur ein Systemdienst. Auch die eigene Ablage, die Windows je
    Prozess kennt (`BNO isolation`), hilft nicht: `KernelBase.dll` verlangt in jedem Prozess zuerst
    alle Rechte am gemeinsamen Ordner. Bekäme der Agent die Anmeldekennung des Nutzers, könnte er den
    Speicher von dessen Programmen lesen. Die App sagt es neben der Einrichtung, der Ausweg ist, den
    Schutz für das Projekt abzuschalten.
  - Ordner, denen ein Programm beim Anlegen eigene Rechte gibt, lehnt Windows im Projekt ab, etwa
    `os.mkdir(…, 0o700)` in Python. Im temporären Ordner geht es, deshalb laufen `pip` und `tempfile`.
  - Git Bash läuft unter Windows nur aus „Git for Windows“, nicht aus einem eigenen MSYS2. Andere
    Programme mit benannten Sperren scheitern aus demselben Grund wie der Rust-Compiler.
  - Antigravity CLI (ADR-0093) kam danach dazu. Seine Adressen folgen Googles Liste, geprüft ist es im
    Schutz mit Netzregeln nur unter Linux. Unter Windows braucht es die Anmeldung in einer Datei, weil
    die Anmeldeinformationen von Windows dem Konto des Nutzers gehören.
  - Kimi Code bemerkt unter Windows geänderte Einstellungen und Skills erst beim nächsten Start, weil
    es dafür den Benutzerordner überwachen müsste.
  - Der eigene Schutz der freien Befehle von Claude Code mit fremdem Modell (ADR-0067) bleibt bei
    Linux mit bubblewrap.
