# Sicherheitslücken melden

*English below.*

Bitte melde Sicherheitslücken nicht in einem öffentlichen Issue. Öffne stattdessen im Repository den Reiter **Security** und klicke auf **Report a vulnerability**. Deine Meldung sehen dann nur die Betreuer des Projekts.

Hilfreich sind: betroffene Version, Betriebssystem, Schritte zum Nachstellen und was jemand damit anrichten könnte. Schreib dazu, ob die Lücke schon ausgenutzt wird, soweit du das weißt. Schicke keine echten Zugangsdaten mit.

## Was danach passiert

1. Wir stellen die Lücke nach und sagen dir in der Meldung, was wir herausgefunden haben.
2. Die Korrektur entsteht verdeckt und erscheint als neue Version.
3. Danach veröffentlichen wir einen Sicherheitshinweis auf GitHub, auf Wunsch mit deinem Namen. Bitte warte so lange mit eigenen Veröffentlichungen.

Wie wir dabei vorgehen, steht im [Ablaufplan](docs/schwachstellen.md).

## Welche Versionen Korrekturen bekommen

Korrekturen gibt es für die jeweils neueste Version, ältere bekommen keine eigenen. Wie lange DEVwerft insgesamt gepflegt wird, ist noch nicht festgelegt.

## Ist mein Download echt?

Ab Version 0.1.3 liegen jeder Version Prüfsummen, eine Stückliste und ein Herkunftsnachweis bei. So prüfst du sie: [Anleitung](docs/nachweise.md).

# Reporting a vulnerability

Please don't report vulnerabilities in a public issue. Open the **Security** tab of the repository and click **Report a vulnerability**. Only the maintainers can see your report.

Helpful details: affected version, operating system, steps to reproduce and what someone could do with it. If you know, tell us whether the vulnerability is already being exploited. Don't include real credentials.

## What happens next

1. We reproduce the vulnerability and tell you in the report what we found.
2. The fix is prepared privately and shipped as a new version.
3. Then we publish a security advisory on GitHub, crediting you if you like. Please hold back your own publication until then.

The [response plan](docs/schwachstellen.md) (in German) describes how we proceed.

## Which versions get fixes

Fixes are provided for the latest version, older versions don't get their own. How long DEVwerft will be maintained overall has not been decided yet.

## Is my download genuine?

From version 0.1.3 on, every version comes with checksums, a bill of materials and a provenance attestation. How to check them: [guide](docs/nachweise.md#english).
