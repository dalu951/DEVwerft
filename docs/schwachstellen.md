# Ablaufplan für Schwachstellen

Für die Betreuer von DEVwerft: Was tun, wenn jemand eine Lücke meldet? Wie man meldet, steht in
[SECURITY.md](../SECURITY.md), die Gründe stehen in [ADR-0092](adr/0092-schwachstellen-und-nachweise.md).

> **Offen:** Ob die Meldepflicht der EU-Verordnung über Cyberresilienz (Cyber Resilience Act, CRA) für
> DEVwerft gilt, ist nicht geklärt. Der Plan richtet sich nach ihren Fristen, damit im Ernstfall nichts
> versäumt wird. Er ist keine Rechtsberatung und kein Eingeständnis einer Pflicht. **An Behörden geht nur
> etwas, wenn der Betreiber es ausdrücklich entscheidet.**

## Zwei Fragen zuerst

1. **Wird die Lücke schon ausgenutzt?** Dafür braucht es verlässliche Hinweise, nicht nur die Möglichkeit.
2. **Gab es einen schweren Vorfall?** Zum Beispiel eine manipulierte Version, einen gestohlenen
   Signierschlüssel oder einen fremden Zugriff auf Repository oder Release-Ablauf.

Zweimal nein: Weiter mit [Beheben](#beheben), ohne Meldefristen. Mindestens einmal ja: Uhrzeit
notieren, ab der das bekannt war. Ab dann laufen die Fristen.

## Fristen bei Ausnutzung oder schwerem Vorfall

Alle Fristen sind Höchstfristen und laufen auch an Wochenenden und Feiertagen.

| Stufe | Ausgenutzte Lücke | Schwerer Vorfall |
|---|---|---|
| Frühwarnung | 24 Stunden ab Kenntnis | 24 Stunden ab Kenntnis |
| Meldung | 72 Stunden ab Kenntnis | 72 Stunden ab Kenntnis |
| Abschlussbericht | 14 Tage, nachdem es eine Abhilfe gibt | 1 Monat nach der Meldung |
| Betroffene informieren | sobald bekannt, mit dem, was sie tun können | ebenso |

Quellen: [Artikel 14 der Verordnung (EU) 2024/2847](https://eur-lex.europa.eu/eli/reg/2024/2847/oj/eng),
[EU-Kommission](https://digital-strategy.ec.europa.eu/en/policies/cra-reporting), gelesen am 24.12.2026.

**Wohin:** über die [Meldeplattform der ENISA](https://www.enisa.europa.eu/cra-srp). Sie leitet an das
zuständige CSIRT weiter, bei Sitz in Deutschland
[CERT-Bund im BSI](https://silicon-saxony.de/bsi-cyber-resilience-act-meldepflicht-startet/). Nötig ist ein
EU-Login-Konto mit zweitem Faktor. Das lässt sich vorab anlegen. Bei der Plattform selbst meldet man
sich laut ENISA erst an, wenn man etwas zu melden hat.

**Wer entscheidet:** nur der Betreiber. Ist die Pflicht noch immer ungeklärt, holt er dafür sofort Rat
ein, die 24 Stunden warten nicht.

## Beheben

1. **Eingang bestätigen** und die Lücke im privaten Hinweis auf GitHub nachstellen.
2. **Betroffene Versionen finden.** Steckt sie in einem fremden Baustein, die Stückliste jeder Version
   durchsuchen:
   `jq -r '.components[] | select(.name == "NAME") | .purl' Devwerft_VERSION_sbom.cdx.json`.
   Bis Version 0.1.1 liegt keine bei. Dann den Tag auschecken und sie mit
   `cargo run -p devwerft-core --example stueckliste -- ORDNER DEVwerft VERSION ZIEL` nachträglich erzeugen.
3. **Schwere festlegen** (CVSS im GitHub-Hinweis) und bei Bedarf dort eine CVE-Nummer anfordern.
4. **Verdeckt korrigieren** im privaten Fork des Hinweises, mit einem Test, der vorher fehlschlägt.
   Dort läuft keine CI, also alle Prüfungen aus `AGENTS.md` lokal ausführen.
5. **Veröffentlichen** wie in [release.md](release.md). Im `CHANGELOG.md` steht, dass eine Lücke
   geschlossen wurde, aber noch keine Anleitung zum Ausnutzen.
6. **Bescheid geben:** Hinweis auf GitHub veröffentlichen, sobald die neue Version da ist. Die App
   meldet sie über die Update-Anzeige. Versionen ohne Updater und das Store-Paket erreicht das nicht,
   sie stehen deshalb ausdrücklich im Hinweis.
7. **Nachlesen:** Warum fiel es nicht früher auf? Den Test, die Regel oder die ADR ergänzen.

**Gibt es noch keine Korrektur,** wird die Lücke aber ausgenutzt, geht der Hinweis trotzdem hinaus: mit
dem, was Nutzer jetzt tun können, zum Beispiel eine Funktion abschalten. Einzelheiten zum Ausnutzen
bleiben weg.

**Ist der Release-Ablauf selbst betroffen,** zuerst Zugänge und Schlüssel sperren und die Release-Seite
prüfen: Stimmen die Dateien noch mit ihrem [Herkunftsnachweis](nachweise.md) überein? Der
Signierschlüssel für Updates lässt sich nicht einfach tauschen, weil installierte Apps nur dem alten
vertrauen. Nutzer müssen die neue Version dann von Hand laden.

## Vorlagen

Zeiten immer mit Zeitzone. Unbekanntes als „noch unbekannt“ eintragen, statt damit auf die nächste
Stufe zu warten. Welche Felder die Plattform gerade verlangt, steht im Glossar der ENISA.

### Frühwarnung (24 Stunden)

```text
Produkt und Versionen:
Bekannt seit (Datum, Uhrzeit, Zeitzone):
Art: ausgenutzte Lücke / schwerer Vorfall
Kurz, was passiert ist:
Bei einem Vorfall: Verdacht auf rechtswidrige oder böswillige Handlung? ja / nein / unklar
Länder, in denen das Produkt verfügbar ist, soweit bekannt:
Ansprechpartner:
```

### Meldung (72 Stunden)

```text
Bezug auf die Frühwarnung:
Art der Lücke und wie sie ausgenutzt wird, allgemein:
Erste Einschätzung von Schwere und Folgen:
Was wir schon getan haben:
Was Nutzer jetzt tun können:
Wie vertraulich sind diese Angaben:
```

### Abschlussbericht

```text
Beschreibung der Lücke oder des Vorfalls, Schwere und Folgen:
Wahrscheinliche Ursache:
Wer sie ausgenutzt hat, falls bekannt:
Korrektur, Version und Datum:
Was noch läuft:
```

### Hinweis an Nutzer

```text
Betroffen: DEVwerft VERSIONEN unter SYSTEM
Was passieren kann, in einem Satz:
Was du jetzt tun solltest:
Behoben in:
Danke an:
```

## Üben

Einmal im Jahr und nach größeren Änderungen am Release-Ablauf eine erfundene Meldung durchspielen, ohne
etwas abzuschicken. Zuletzt am 24.12.2026. Dabei fiel auf und ist oben eingearbeitet:

- Für ältere Versionen gab es keine Stückliste. Sie lässt sich aus dem Tag in unter einer Minute erzeugen.
- Der private Fork eines Hinweises hat keine CI.
- Ein Release dauert gut eine halbe Stunde. Findet GitHub keinen macOS-Rechner, werden daraus
  Stunden. Der Hinweis an Nutzer darf bei laufender Ausnutzung nicht darauf warten.
- Tag und Release kann nur der Betreiber freigeben. Ist er nicht erreichbar, geht nichts hinaus.
