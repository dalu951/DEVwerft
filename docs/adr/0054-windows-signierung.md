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
  | Microsoft Store als MSIX | 0 € | keine | Tauri baut kein MSIX, Start der Agenten aus dem Paket ist ungeprüft |
  | [SignPath Foundation](https://signpath.org/terms) | 0 € | sinkt mit der Zeit | verlangt nachweisbare Bekanntheit |
  | [Certum Open Source](https://shop.certum.eu/open-source-code-signing-on-simplysign.html) | 49 € laut Shop | sinkt mit der Zeit | bürgerlicher Name im Zertifikat, Freigabe per Handy-App |
  | Azure Artifact Signing | rund 10 $ im Monat | sinkt mit der Zeit | Zulassung als Kleinunternehmer offen |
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
  - **Azure wird nicht mehr empfohlen**, die Anbindung bleibt aber im Workflow.
- **Geplantes Modell-Abo:** Die Bedingungen von SignPath verbieten kommerzielle Doppellizenzen und
  nicht quelloffene Bestandteile. Einen bezahlten Dienst, den eine quelloffene App optional nutzt,
  erwähnen sie nicht. Ob das in Ordnung ist, entscheidet SignPath, deshalb wird das Abo im Antrag
  offen genannt.
- **Offen:** Eine Probe, ob DEVwerft als MSIX-Paket installierte Agenten starten kann. Gelingt sie, ist
  der Store der einzige Weg ganz ohne Warnung. Im Store-Paket muss der eigene Updater aus bleiben.
- **Folgen:** Bis dahin bleiben Windows-Pakete unsigniert, und die Release-Seite sagt das.
