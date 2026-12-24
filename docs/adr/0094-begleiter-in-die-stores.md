# ADR-0094: Begleiter-App für die Stores vorbereiten

- **Status:** angenommen (2026-12-24), ergänzt ADR-0015, ADR-0020 und ADR-0078
- **Kontext:** Den Begleiter konnte nur nutzen, wer ihn selbst baut. Die CI baute Testpakete für Android, die sich nicht
  aktualisieren lassen und das Symbol von Tauri trugen. Apple und Google verlangen außerdem einen Weg für Prüfer ohne Desktop,
  Zustimmung vor der Weitergabe an fremde KI, Datenangaben und eine Datenschutzerklärung in der App. Konten und echte Schlüssel
  gehören Daniel, alles andere soll fertig bereitliegen.
- **Entscheidung:**
  - **Die Vorführung ist ein erfundener Rechner, keine zweite Oberfläche.** `demo/desktop.ts` versteht dieselben Befehle wie die
    Tauri-Seite und antwortet über denselben Kanal. Jede Ansicht läuft also mit echtem Code. Eine neue `Ask` ohne Beispiel fällt
    beim Übersetzen auf. Solange sie läuft, erreicht kein Befehl für Rechner oder Sitzungen den Kern, gespeichert wird nichts.
  - **Zustimmung an einer Stelle:** `companion.ts` fragt vor der ersten Nachricht, die bei einem KI-Anbieter landen kann, und
    nennt die Anbieter. Lesen, Anhalten und Zurückziehen gehen ohne. Wer ablehnt, behält seinen Text.
  - **„Datenschutz und KI“ in der App:** was gespeichert wird, wohin etwas geht, Zustimmung zurücknehmen, Datenschutzerklärung und
    KI-Antwort melden. Die Oberfläche nennt nur den Namen der Seite, die Adresse kennt allein der Rust-Teil. Geöffnet wird sie
    innerhalb der App, weil Google das zum Melden verlangt.
  - **Signiert wird nach dem Bauen, in einem eigenen Job.** Fremder Code aus npm, Cargo und Gradle läuft nie neben dem Schlüssel.
    `scripts/android-sign.sh` prüft Signatur, 16-KB-Ausrichtung, dass es kein Testpaket ist, und auf Wunsch den Fingerabdruck.
  - **Die Probe gehört in die CI:** Ändert sich etwas an der App-Hülle, signiert die CI zwei Versionen mit einem Schlüssel, den
    sie danach vergisst, und installiert, startet und aktualisiert sie im Emulator. Ein Paket mit fremdem Schlüssel muss Android ablehnen.
  - **Versionsnummer für Android ist die Laufnummer**, wie bei iOS. So lässt sich dieselbe Version nach einer Ablehnung neu einreichen.
  - **Der Schlüssel der Kopplung bleibt auf dem Gerät:** Android nimmt die Daten der App nicht in Sicherungen auf.
  - **Nichts geht von selbst in einen Store.** Der Workflow läuft von Hand und legt nur Artefakte ab.
- **Verworfen:**
  - *Signieren in Gradle:* Der Schlüssel läge im selben Prozess wie alle Gradle-Erweiterungen.
  - *Vorführung über einen öffentlichen Demo-Rechner:* bräuchte einen Server des Projekts und könnte während der Prüfung ausfallen.
  - *Zustimmung schon beim Koppeln:* Wer nur zusehen will, müsste zustimmen, obwohl nichts an eine KI geht.
  - *Verschlüsselung bei Apple pauschal als „ausgenommen“ angeben:* Die App bringt eigene TLS-Bausteine mit. Apple fragt jetzt
    beim Einreichen nach, die Antwort steht in `docs/begleiter/store.md`.
- **Folgen und Grenzen:**
  - Der QR-Scanner unter Android ist ML Kit von Google und meldet Google technische Daten. Das widerspricht der Regel „keine
    Telemetrie“ und steht deshalb offen in App, Datenschutzerklärung und Store-Angaben. Ein Scanner ohne Google wäre der nächste
    Schritt, braucht aber Tests auf echten Telefonen.
  - Ob Apple Regel 4.2.7 (Fernsteuer-Apps nur im lokalen Netz) anwendet, ist offen. Die Begründung und zwei Auswege liegen bereit.
  - Das Meldeformular braucht ein GitHub-Konto. Ohne eigenen Server gibt es keinen besseren Weg.
  - Kamera und Mitteilungen sind auf echten Geräten ungeprüft, der iOS-Weg bis TestFlight ebenso.
  - iroh zieht unter iOS die Bibliotheken `netdev` und `system-configuration` mit. Sie nutzen Funktionen aus
    `SystemConfiguration`, die Apple nur für macOS dokumentiert. Beanstandet Apple das beim Hochladen (ITMS-90338), muss
    iroh aktualisiert oder angepasst werden. `scripts/ios-prepare.sh` bindet die nötigen Systembibliotheken ein.
