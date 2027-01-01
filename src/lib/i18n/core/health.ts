// Codegesundheit (ADR-0161). Links der Satz aus dem Rust-Code (ADR-0089).
export default {
  "Die Liste der Aufräumversuche ist nicht lesbar: {0}": "The list of cleanups cannot be read: {0}",
  "Die Liste der Aufräumversuche ließ sich nicht speichern: {0}": "The list of cleanups could not be saved: {0}",
  "In diesem Projekt wird gerade schon aufgeräumt.": "This project is already being tidied up.",
  "In diesem Projekt wird gerade aufgeräumt.": "This project is being tidied up right now.",
  "In diesem Projekt wurde in den letzten 30 Tagen schon aufgeräumt.": "This project was already tidied up in the last 30 days.",
  "Der letzte Aufräumvorschlag wartet noch auf dich. Übernimm oder verwirf ihn zuerst.":
    "The last cleanup is still waiting for you. Accept or discard it first.",
  "Hier gibt es gerade nichts aufzuräumen.": "There is nothing to tidy up here right now.",

  "Schon vor dem Aufräumen ist eine Prüfung rot: {}": "A check was already failing before the cleanup: {}",
  "Schon vor dem Aufräumen klappt im Browser nicht alles: {}": "Something already did not work in the browser before the cleanup: {}",
  "Ohne laufende Tests zeigt niemand, ob nach dem Aufräumen noch alles geht.":
    "Without working tests, nothing shows whether everything still works after a cleanup.",
  "Die Klickwege des Projekts ließen sich im Browser nicht nachspielen.": "The project's click paths could not be replayed in the browser.",

  "Der Agent hat nichts geändert.": "The agent did not change anything.",
  "Der Agent hat Tests oder andere Dateien geändert, die bleiben müssen: {list}":
    "The agent changed tests or other files that have to stay as they are: {list}",
  "Danach ist Code für Menschen nicht mehr lesbar: {list}": "Afterwards, people could no longer read this code: {list}",
  "Der Agent hat eine Prüfung stummgeschaltet: {list}": "The agent silenced a check: {list}",
  "Die Änderung ist für einen kleinen Schritt zu groß.": "The change is too big for a small step.",
  "Der Hook „{hook}“ hat den Commit abgelehnt.": "The hook “{hook}” rejected the commit.",
  "Danach gäbe es mehr unbenutzten Code als vorher.": "Afterwards there would be more unused code than before.",
  "Danach stünde mehr Code doppelt da als vorher.": "Afterwards more code would be duplicated than before.",
  "Danach wären lange Dateien noch länger als vorher.": "Afterwards long files would be even longer than before.",
  "Danach wäre der Code verwickelter als vorher.": "Afterwards the code would be more tangled than before.",
  "Der Code wurde nicht messbar einfacher.": "The code did not get measurably simpler.",
  "Der Code wurde nicht kürzer: vorher {} Zeilen, nachher {}.": "The code did not get shorter: {} lines before, {} after.",
  "In der Änderung steht etwas, das wie Zugangsdaten aussieht.": "The change contains something that looks like credentials.",
  "Nach dem Aufräumen klappen Prüfungen nicht mehr: {}": "After the cleanup, these checks no longer pass: {}",
  "Nach dem Aufräumen klappt im Browser nicht mehr alles: {failed}": "After the cleanup, something no longer works in the browser: {failed}",
  "Nach zwei Stunden war noch kein Ende in Sicht.": "After two hours there was still no end in sight.",
  "Das Aufräumen brach unerwartet ab.": "The cleanup stopped unexpectedly.",
};
