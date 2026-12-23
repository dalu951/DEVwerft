# ADR-0054: Windows-Signierung für ein Open-Source-Projekt aus der EU

- **Status:** angenommen (2026-12-23), ersetzt die Windows-Empfehlung aus ADR-0020
- **Kontext:** Windows warnt beim Installieren, weil DEVwerft nicht signiert ist. ADR-0020 empfahl
  Azure Artifact Signing. Das steht Einzelpersonen nur in den USA und Kanada offen, Organisationen
  auch in der EU ([Microsoft](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart)).
  Der Betreiber ist Kleinunternehmer in Deutschland. Ob das als Organisation gilt, ist nicht
  verbindlich geklärt.
- **Wichtig für alle Wege außer dem Store:** Eine Signatur nimmt die SmartScreen-Warnung nicht sofort
  weg. Sie nennt den Herausgeber, und das Vertrauen wächst mit den Downloads. Das gilt auch für
  teure EV-Zertifikate ([Microsoft](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)).
- **Optionen (Stand 23.12.2026):**

  | Weg | Kosten | Warnung | Haken |
  |---|---|---|---|
  | Microsoft Store als MSIX | 0 € | keine | Tauri baut kein MSIX, Microsoft prüft jede Fassung, Firmenkonto nötig |
  | [SignPath Foundation](https://signpath.org/terms) | 0 € | sinkt mit der Zeit | verlangt nachweisbare Bekanntheit |
  | [Certum Open Source](https://shop.certum.eu/open-source-code-signing-on-simplysign.html) | 49 € laut Shop | sinkt mit der Zeit | bürgerlicher Name im Zertifikat, Freigabe per Handy-App |
  | Azure Artifact Signing | rund 10 $ im Monat | sinkt mit der Zeit | für Gewerbetreibende möglich, Zulassung unsicher |
  | OV-Zertifikat | 150 bis 300 $ im Jahr | sinkt mit der Zeit | Schlüssel nur auf Hardware oder in der Cloud |

- **Entscheidung:**
  - **SignPath bleibt der Weg für den direkten Download.** Die Richtlinie
    [`docs/code-signing-policy.md`](../code-signing-policy.md) steht schon jetzt im Repo und sagt
    offen, dass noch nicht signiert wird.
  - **Beantragt wird erst mit Belegen von außen**, etwa Artikeln, Diskussionen oder Downloads. Ein
    vergleichbar junges Projekt wurde am 14.12.2026 noch am selben Tag
    [wegen zu geringer Bekanntheit abgelehnt](https://github.com/ACT91/Developaa/pull/10).
  - **Der Workflow bleibt unverändert.** Die SignPath-Anbindung braucht Kennungen, die es erst nach
    der Aufnahme gibt.
  - **Azure ist ein möglicher Weg für Gewerbetreibende, aber kein sicherer.** Ein
    Microsoft-Mitarbeiter verweist Einzelunternehmer aus Deutschland auf „Organization → Public“,
    [ohne die Aufnahme zuzusagen](https://learn.microsoft.com/en-us/answers/questions/6074190/artifact-signing-for-a-sole-proprietor-in-germany).
    Die Übersicht zur Paketsignierung nennt außerdem
    [mindestens drei Jahre nachweisbare Steuerhistorie](https://learn.microsoft.com/en-us/windows/msix/package/signing-package-overview).
    Ein vorhandenes Azure-Konto allein genügt nicht. Die Anbindung bleibt im Workflow.
- **Geplantes Modell-Abo:** Die Bedingungen von SignPath verbieten kommerzielle Doppellizenzen und
  nicht quelloffene Bestandteile. Einen bezahlten Dienst, den eine quelloffene App optional nutzt,
  erwähnen sie nicht. Ob das in Ordnung ist, entscheidet SignPath, deshalb wird das Abo im Antrag
  offen genannt.
- **Probe im Store-Format (23.12.2026):** DEVwerft wurde als MSIX gepackt, mit einem Testzertifikat
  signiert und auf einem GitHub-Runner mit Windows installiert.
  - **Geht:** Projekt anlegen, Agenten erkennen, Einrichtung, Zugangsschlüssel im Schlüsselbund,
    Terminal und eine Sitzung mit Claude Code (als `.exe` installiert, mit nachgestelltem Modell). Der
    Agent hat eine Datei ins Projekt geschrieben, die auch außerhalb des Pakets sichtbar ist.
  - **Anders als sonst:** Windows legt die App-Daten in einen eigenen Ordner des Pakets um. Eine
    vorhandene Installation gibt ihre Daten also nicht von selbst weiter.
  - **Nicht geprüft:** andere Agenten, ein echtes Modell, ein Benutzer ohne Administratorrechte und
    die Prüfung durch Microsoft.
- **Bedingungen des Store:** Wer beruflich handelt, braucht ein Firmenkonto
  ([Richtlinie 10.14](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies)). Es ist
  kostenlos und verlangt eine D-U-N-S-Nummer oder Unternehmensunterlagen
  ([Microsoft](https://learn.microsoft.com/en-gb/windows/apps/publish/whats-new-company-developer)).
  Die Beschreibung muss nennen, dass Agenten anderer Hersteller nötig sind (10.2.4) und dass
  KI-Inhalte entstehen, und Nutzer brauchen einen Weg, unangemessene Inhalte zu melden (11.16).
- **Store-Paket (vorbereitet am 23.12.2026):** Der Workflow `store.yml` baut es, `scripts/store-package.mjs`
  stellt den Inhalt zusammen. Eingereicht wird von Hand.
  - **Dieselben Ordner wie der direkte Download.** Die Umleitung ist abgeschaltet
    (`unvirtualizedResources`). Sonst lägen Programme, die ein Agent mit `npm install -g` installiert,
    unsichtbar im Ordner des Pakets. Microsoft muss dieses Recht und `runFullTrust` bei der Einreichung
    genehmigen. Lehnt es das erste ab, geht es auch mit Umleitung.
  - **Erkennung zur Laufzeit** (`commands/system.rs`): Im Paket bleibt der eigene Updater aus, der
    Autostart läuft über `windows.startupTask`, und Meldungen nutzen die Kennung des Pakets. Es bleibt
    bei einem Programm für beide Wege.
  - **Geprüft unter Windows:** Sitzung mit Claude Code, Autostart ein und aus, Meldung beim Schließen,
    kein eigener Updater. Der Start bei einer echten Anmeldung am Rechner ist noch nicht geprüft.
  - **KI-Antwort melden** steht unter „Einrichtung“ und öffnet ein leeres Formular (11.16).
- **Offen:** Ob DEVwerft in den Store geht, entscheidet der Betreiber. Es ist der einzige Weg ganz ohne
  Warnung.
- **Folgen:** Bis dahin bleiben Windows-Pakete unsigniert, und die Release-Seite sagt das.
