# ADR-0025: CI-Wächter mit automatischer Reparatur

## Status
Angenommen (19.12.2026)

## Kontext
Rote CI fällt oft erst auf, wenn jemand nachsieht, und das Beheben ist meist
Routine: Protokoll lesen, Ursache finden, kleine Änderung, neu pushen. Devwerft
kennt bereits Git-Dienste (`Forge`), Agenten (`HarnessAgent`) und lokale
Prüfungen (`SystemChecker`).

## Entscheidung
- `Forge::ci_checks` liefert die einzelnen Prüfungen eines Commits mit einer
  Protokoll-Kennung, `Forge::ci_log` das Protokoll als Text: GitHub
  (Actions-Jobs), Gitea/Forgejo (Actions-Jobs, ab der Actions-API), GitLab
  (Job-Trace), Bitbucket Cloud (fehlgeschlagene Pipeline-Schritte), Azure
  DevOps (fehlgeschlagene Aufgaben der Build-Timeline). `ci_status` fasst nur
  noch zusammen. Dienste ohne Einzelprüfungen behalten ihren `ci_status`.
- `devwerft_core::ciwatch` schneidet aus dem Protokoll die Fehlerzeilen mit
  Umfeld und das Ende heraus (ohne Farbcodes und Zeitstempel), entscheidet
  über die Reparatur (`FixLedger`) und führt sie aus (`Repair`).
- Schutzregeln: nur bei sauberem Arbeitsordner und ohne anderen Agenten im
  Projekt; jeder Commit wird höchstens einmal repariert; nach zwei Versuchen in
  Folge pro Branch nur noch von Hand; grüne CI setzt zurück. Der Hauptbranch
  (laut `origin/HEAD`, sonst main/master/trunk/develop) wird nie direkt
  gepusht: Die Reparatur kommt auf `devwerft/ci-reparatur-<sha>` mit Pull
  Request, danach kehrt das Projekt auf den Hauptbranch zurück.
- Devwerft glaubt dem Agenten nicht: Nach der Änderung laufen die lokalen
  Prüfungen und der Secret-Scan, bei Rot bessert der Agent bis zu zweimal nach.
  Ohne Änderung (z. B. Netzstörung im Runner) wird nichts committet, der Grund
  des Agenten steht in der Oberfläche.
- Ein Hintergrund-Thread prüft alle Projekte der Liste (Standard alle 120 s,
  30 s solange etwas läuft) und meldet Stände über das Ereignis `ci-watch`,
  den Fortschritt über `ci-fix`. Einstellungen in `ci-waechter.json`,
  Versuche in `ci-reparaturen.json` im Konfigordner.
- Die ECC-Arbeitsweise bleibt unsichtbar (ADR-0008): Die Oberfläche spricht nur
  von „CI“, „reparieren“ und den Schritten.

## Folgen
- Tokens brauchen Leserechte auf CI-Protokolle (GitHub: Actions read).
- Bitbucket findet die Pipeline über die Liste der letzten 100 Pipelines.
- Benachrichtigungen außerhalb der App (Tray) übernimmt der Autopilot.
