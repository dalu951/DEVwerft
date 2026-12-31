import { defineMessages } from "../core";

// Lizenzen der verwendeten Pakete (ADR-0131).
export default defineMessages({
  de: {
    "license.title": "Lizenzen der Pakete",
    "license.checking": "Lese die Lizenzen …",
    "license.failed": "Lizenzen nicht gelesen",
    "license.allFine": "Alle Lizenzen sind unproblematisch",
    "license.none": "Keine fremden Pakete gefunden",
    "license.partial": "Nicht alle Pakete lassen sich nachlesen",
    "license.duties": { one: "{count} Paket bringt Pflichten mit", other: "{count} Pakete bringen Pflichten mit" },
    "license.unclear": { one: "Bei {count} Paket ist die Lizenz unklar", other: "Bei {count} Paketen ist die Lizenz unklar" },
    "license.fine": {
      one: "{count} Paket ist unproblematisch. Es verlangt höchstens, dass Name und Lizenztext dabei sind.",
      other: "{count} Pakete sind unproblematisch. Sie verlangen höchstens, dass Name und Lizenztext dabei sind.",
    },
    "license.dutiesTitle": "Bringt Pflichten mit",
    "license.dutiesText":
      "Diese Lizenzen verlangen mehr, etwa Änderungen oder sogar deinen eigenen Quellcode offenzulegen, oder sie schränken die Nutzung ein. Bei Werkzeugen, die nur beim Bauen helfen, spielt das oft keine Rolle.",
    "license.unclearTitle": "Unklar",
    "license.unclearText":
      "Hier fehlt eine Angabe, oder DEVwerft kann sie nicht einordnen. Sieh auf der Seite des Pakets nach, bevor du dein Produkt verkaufst.",
    "license.colVersion": "Version",
    "license.colLicense": "Lizenz",
    "license.notStated": "keine Angabe",
    "license.notInstalled": "keine Angabe gefunden, das Paket ist hier nicht installiert",
    "license.uncheckedTitle": "Nicht erfasst",
    "license.save": "Lizenztexte speichern",
    "license.kind": "Textdatei",
    "license.saved": {
      zero: "Gespeichert, aber auf diesem Rechner lag kein Lizenztext.",
      one: "Gespeichert, mit dem Lizenztext von {count} Paket.",
      other: "Gespeichert, mit den Lizenztexten von {count} Paketen.",
    },
    "license.savedMissing": {
      one: "Bei {count} Paket lag keiner, es steht am Ende der Datei.",
      other: "Bei {count} Paketen lag keiner, sie stehen am Ende der Datei.",
    },
    "license.noAdvice": "Das ist ein Hinweis und keine Rechtsberatung. DEVwerft liest nur, was die Pakete selbst angeben, und blockiert nichts.",
    "license.publishHint": "Welche das sind, steht unter „Repo-Pflege“ bei den Abhängigkeiten. Das ist ein Hinweis und keine Rechtsberatung.",
  },
  en: {
    "license.title": "Package licenses",
    "license.checking": "Reading the licenses …",
    "license.failed": "Licenses not read",
    "license.allFine": "All licenses are unproblematic",
    "license.none": "No third-party packages found",
    "license.partial": "Not all packages can be looked up",
    "license.duties": { one: "{count} package comes with obligations", other: "{count} packages come with obligations" },
    "license.unclear": { one: "The license of {count} package is unclear", other: "The licenses of {count} packages are unclear" },
    "license.fine": {
      one: "{count} package is unproblematic. At most it requires its name and license text to be included.",
      other: "{count} packages are unproblematic. At most they require their name and license text to be included.",
    },
    "license.dutiesTitle": "Comes with obligations",
    "license.dutiesText":
      "These licenses ask for more, such as disclosing changes or even your own source code, or they restrict use. For tools that only help with building, this often does not matter.",
    "license.unclearTitle": "Unclear",
    "license.unclearText":
      "There is no statement here, or DEVwerft cannot classify it. Check the page of the package before you sell your product.",
    "license.colVersion": "Version",
    "license.colLicense": "License",
    "license.notStated": "not stated",
    "license.notInstalled": "no statement found, the package is not installed here",
    "license.uncheckedTitle": "Not covered",
    "license.save": "Save license texts",
    "license.kind": "Text file",
    "license.saved": {
      zero: "Saved, but there was no license text on this computer.",
      one: "Saved, with the license text of {count} package.",
      other: "Saved, with the license texts of {count} packages.",
    },
    "license.savedMissing": {
      one: "{count} package had none, it is listed at the end of the file.",
      other: "{count} packages had none, they are listed at the end of the file.",
    },
    "license.noAdvice": "This is a pointer, not legal advice. DEVwerft only reads what the packages state themselves and blocks nothing.",
    "license.publishHint": "You can see which ones under “Repo care”, next to the dependencies. This is a pointer, not legal advice.",
  },
});
