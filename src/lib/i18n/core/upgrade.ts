// Große Versionssprünge geführt umstellen (ADR-0091). Links der Satz aus dem Rust-Code (ADR-0089).
export default {
  "„{0}“ steht in keinem Manifest des Projekts": "“{0}” is not in any manifest of the project",
  "Die Versionen passen nicht zusammen": "The versions do not fit together",
  "{} should be {}, but the lockfile has {}.": "{} should be {}, but the lockfile has {}.",

  "„{}“ steht im neuesten Stand nicht in den Abhängigkeiten.": "“{}” is not among the dependencies in the latest state.",
  "Der neueste Stand nutzt „{}“ schon in {version}.": "The latest state already uses “{}” in {version}.",
  "Die Arbeitskopie ließ sich nicht einrichten: {}": "The working copy could not be set up: {}",
  "Schon vor der Umstellung sind Prüfungen rot: {}{}": "Checks were already failing before the migration: {}{}",
  "Keine Prüfung des Projekts zeigt, ob nach der Umstellung noch alles läuft. Dafür braucht es Tests, eine Typprüfung oder einen Build.":
    "No check of the project shows whether everything still works after the migration. That takes tests, a type check or a build.",
  "Die Antwort des Agenten war nicht lesbar.": "The agent's reply was not readable.",
  "Der Agent rät von der Umstellung ab.": "The agent advises against the migration.",
  "Der Agent kommt nicht weiter.": "The agent cannot get any further.",
  "Es gibt keine Versionen, die zusammenpassen.": "There are no versions that fit together.",
  "Die neue Version bringt Pakete mit, die DEVwerft noch zurückhält.": "The new version brings packages that DEVwerft is still holding back.",
  "In der Änderung steht etwas, das wie Zugangsdaten aussieht.": "The change contains something that looks like credentials.",
  "Auch nach {FIXES} Nachbesserungen sind Prüfungen rot: {}{}": "Checks are still failing after {FIXES} rounds of fixes: {}{}",
  "Der Agent findet keine Lösung für rote Prüfungen: {}": "The agent finds no solution for failing checks: {}",
  "Es stehen noch Stellen der alten Version im Projekt.": "The project still contains places from the old version.",

  "Die Liste der Umstellungen ist nicht lesbar: {0}": "The list of migrations cannot be read: {0}",
  "Die Liste der Umstellungen ließ sich nicht speichern: {0}": "The list of migrations could not be saved: {0}",
  "Für dieses Projekt läuft schon eine Umstellung.": "A migration is already running for this project.",
  "Diese Umstellung gibt es nicht mehr.": "This migration no longer exists.",
  "DEVwerft wurde währenddessen beendet.": "DEVwerft was closed in the meantime.",
  "Für eine Umstellung muss der Agent ändern dürfen.": "For a migration, the agent must be allowed to make changes.",
  "Die Umstellung läuft noch.": "The migration is still running.",
  "Nur eine fertige Umstellung lässt sich veröffentlichen.": "Only a finished migration can be published.",
  "Diese Umstellung lässt sich nicht fortsetzen. Beginne sie neu.": "This migration cannot be continued. Start it again.",
  "Die Arbeitskopie dieser Umstellung fehlt oder passt nicht mehr zum gespeicherten Stand. Verwirf die Umstellung und beginne sie neu.":
    "The working copy of this migration is missing or no longer matches the saved state. Discard the migration and start it again.",
  "Die Umstellung brach unerwartet ab.": "The migration ended unexpectedly.",
};
