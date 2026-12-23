# Repo-Pflege: aktuell und sicher bleiben

Software altert, auch wenn niemand sie anfasst. Unter **Repo-Pflege** hält DEVwerft dein Projekt in Ordnung.

## Was gepflegt wird

- **Branches:** Findet Erledigtes und Liegengebliebenes. Gelöschtes kannst du zurückholen.
- **Abhängigkeiten:** Findet neue Versionen der Bausteine. „Sicher aktualisieren“ arbeitet auf einem eigenen Branch.
- **Sicherheit:** Gleicht die Bausteine mit bekannten Sicherheitslücken ab und sucht nach Passwörtern im Code.
- **Issues & PRs:** Schlägt Labels vor und findet, was lange liegt.
- **Reviews:** Ein Agent prüft eingehende Pull Requests. Du entscheidest, was als Kommentar abgeschickt wird.
- **Releases:** Bereitet eine neue Version vor, samt Liste der Änderungen. „Veröffentlichen“ überträgt sie zu deinem Git-Dienst.

## Autopilot

Der Autopilot erledigt die Prüfungen nach Zeitplan. Er ist aus, bis du ihn im Reiter „Autopilot“ für ein Projekt einschaltest.

- Er meldet sich nur, wenn etwas Neues ansteht.
- Auf Wunsch schlägt er Updates als Pull Request vor. Zusammenführen entscheidest immer du.
- Verpasste Termine holt er nach, sobald der Rechner wieder läuft.
- Auf Wunsch läuft DEVwerft beim Schließen im Infobereich weiter oder startet mit dem Rechner.

## Sicherheitswache

Die Sicherheitswache im Reiter „Sicherheit“ sieht stündlich nach, ob neue Sicherheitslücken bekannt wurden, und prüft dann sofort deine Projekte. Auch sie ist aus, bis du sie einschaltest.

## Wenn die CI rot wird

CI nennt man die automatischen Prüfungen beim Git-Dienst. Schlagen sie fehl, zeigt DEVwerft das Protokoll. „Jetzt reparieren“ lässt einen Agenten die Ursache beheben. Mit „Rote CI selbst reparieren“ geschieht das von allein: auf Feature-Branches als weiterer Commit, auf dem Hauptbranch als Pull Request. Nach zwei erfolglosen Versuchen hört DEVwerft auf und meldet sich.
