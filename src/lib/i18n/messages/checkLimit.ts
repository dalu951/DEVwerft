import { defineMessages } from "../core";

// Wie lange Tests, Lint und Build laufen dürfen.
export default defineMessages({
  de: {
    "checkLimit.title": "Zeitlimit für Prüfungen",
    "checkLimit.hint":
      "Wird ein Testlauf oder Build bis dahin nicht fertig, beendet DEVwerft ihn und lässt den Agenten nachbessern. Gilt je Prüfung und für alle Projekte.",
    "checkLimit.minutes": "Minuten",
    "checkLimit.range": "Trage eine ganze Zahl von {min} bis {max} ein.",
  },
  en: {
    "checkLimit.title": "Time limit for checks",
    "checkLimit.hint":
      "If a test run or build has not finished by then, DEVwerft ends it and has the agent fix it. Applies to each check and to all projects.",
    "checkLimit.minutes": "minutes",
    "checkLimit.range": "Enter a whole number from {min} to {max}.",
  },
});
