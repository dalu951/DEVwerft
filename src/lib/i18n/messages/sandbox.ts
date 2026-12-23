import { defineMessages } from "../core";

// Schutz des Rechners vor Fehlgriffen der Agenten.
export default defineMessages({
  de: {
    "sandbox.title": "Schutz deines Rechners",
    "sandbox.on": "Geschützt",
    "sandbox.limited": "Teilweise geschützt",
    "sandbox.off": "Schutz aus",
    "sandbox.onText":
      "Agenten sehen nur dein Projekt und die Werkzeuge, die sie brauchen. Passwörter, Schlüssel und andere Ordner bleiben für sie unsichtbar. Du musst dafür nichts einrichten.",
    "sandbox.basicText":
      "Agenten kommen nur an dein Projekt und die Werkzeuge, die sie brauchen. Passwörter, Schlüssel und andere Ordner bleiben gesperrt. Du musst dafür nichts einrichten.",
    "sandbox.limitedText":
      "Auf diesem System kann DEVwerft Agenten noch nicht vollständig abschotten. Zugangsdaten aus der Umgebung bekommen sie nicht, deine Ordner könnten sie aber lesen. Du kannst normal weiterarbeiten. Wähle die Stufe „Vorsichtig“, wenn du sichergehen willst.",
    "sandbox.offText":
      "In diesem Projekt können Agenten alles lesen und ändern, was du selbst lesen und ändern kannst.",
    "sandbox.toggle": "Agenten in „{name}“ abschotten",
    "sandbox.toggleHint": "Gilt für den nächsten Start. Laufende Agenten ändern sich nicht.",
    "sandbox.folders": "Weitere Ordner erlauben",
    "sandbox.foldersHint": "Nur nötig, wenn dein Projekt Dateien aus einem anderen Ordner braucht.",
    "sandbox.addFolder": "Ordner wählen …",
    "sandbox.write": "Darf ändern",
    "sandbox.remove": "Entfernen",
    "sandbox.removeNamed": "{path} entfernen",
    "sandbox.open": "Schutz ansehen",
  },
  en: {
    "sandbox.title": "Protection for your computer",
    "sandbox.on": "Protected",
    "sandbox.limited": "Partly protected",
    "sandbox.off": "Protection off",
    "sandbox.onText":
      "Agents only see your project and the tools they need. Passwords, keys and other folders stay invisible to them. There is nothing to set up.",
    "sandbox.basicText":
      "Agents only reach your project and the tools they need. Passwords, keys and other folders stay locked. There is nothing to set up.",
    "sandbox.limitedText":
      "DEVwerft cannot fully isolate agents on this system yet. They do not get credentials from the environment, but they could read your folders. You can keep working as usual. Pick “Careful” if you want to be on the safe side.",
    "sandbox.offText": "In this project, agents can read and change everything you can read and change yourself.",
    "sandbox.toggle": "Isolate agents in “{name}”",
    "sandbox.toggleHint": "Applies from the next start. Running agents do not change.",
    "sandbox.folders": "Allow more folders",
    "sandbox.foldersHint": "Only needed if your project uses files from another folder.",
    "sandbox.addFolder": "Choose folder …",
    "sandbox.write": "May change",
    "sandbox.remove": "Remove",
    "sandbox.removeNamed": "Remove {path}",
    "sandbox.open": "View protection",
  },
});
