import { defineMessages } from "../core";

// Schutz des Rechners vor Fehlgriffen der Agenten.
export default defineMessages({
  de: {
    "sandbox.title": "Schutz deines Rechners",
    "sandbox.on": "Geschützt",
    "sandbox.limited": "Teilweise geschützt",
    "sandbox.off": "Schutz aus",
    "sandbox.onText":
      "Agenten sehen nur dein Projekt und die Werkzeuge, die sie brauchen. Passwörter, Schlüssel und andere Ordner bleiben für sie unsichtbar.",
    "sandbox.basicText":
      "Agenten kommen nur an dein Projekt und die Werkzeuge, die sie brauchen. Passwörter, Schlüssel und andere Ordner bleiben gesperrt.",
    "sandbox.limitedText":
      "Auf diesem System kann DEVwerft Agenten noch nicht vollständig abschotten. Zugangsdaten aus der Umgebung bekommen sie nicht, deine Ordner könnten sie aber lesen. Du kannst normal weiterarbeiten. Wähle die Stufe „Vorsichtig“, wenn du sichergehen willst.",
    "sandbox.setupText":
      "Zugangsdaten aus der Umgebung bekommen Agenten nicht, deine Ordner könnten sie aber noch lesen. Richte den Schutz einmal ein, dann sehen sie nur noch dein Projekt und ihre Werkzeuge.",
    "sandbox.setup": "Schutz einrichten",
    "sandbox.setupHint":
      "Windows fragt einmal nach Administratorrechten. DEVwerft legt damit zwei Konten an, unter denen nur Agenten arbeiten. Du siehst sie beim Anmelden nicht.",
    "sandbox.setupLimit":
      "Rust und .NET lassen sich unter Windows im Schutz nicht übersetzen. Schalte ihn für solche Projekte ab.",
    "sandbox.settingUp": "Der Schutz wird eingerichtet. Das kann ein paar Minuten dauern …",
    "sandbox.removeSetup": "Einrichtung entfernen",
    "sandbox.removeSetupHint": "Löscht die Konten der Agenten wieder. Danach sind sie nur noch teilweise abgeschottet.",
    "sandbox.removing": "Die Konten werden entfernt …",
    "sandbox.net": "Internet nur für erlaubte Ziele",
    "sandbox.netHint":
      "Agenten erreichen dann ihr Modell, die üblichen Paketverzeichnisse und was du hier erlaubst. Alles andere ist gesperrt.",
    "sandbox.netMissing": "Auf diesem Rechner lässt sich das Internet für Agenten nicht einschränken.",
    "sandbox.netStuck": "Agenten starten in diesem Projekt erst wieder, wenn du die Einschränkung ausschaltest.",
    "sandbox.hosts": "Erlaubte Ziele",
    "sandbox.host": "Weiteres Ziel, zum Beispiel docs.rs",
    "sandbox.allow": "Erlauben",
    "sandbox.allowNamed": "{host} erlauben",
    "sandbox.blocked": "Zuletzt gesperrt",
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
      "Agents only see your project and the tools they need. Passwords, keys and other folders stay invisible to them.",
    "sandbox.basicText":
      "Agents only reach your project and the tools they need. Passwords, keys and other folders stay locked.",
    "sandbox.limitedText":
      "DEVwerft cannot fully isolate agents on this system yet. They do not get credentials from the environment, but they could read your folders. You can keep working as usual. Pick “Careful” if you want to be on the safe side.",
    "sandbox.setupText":
      "Agents do not get credentials from the environment, but they could still read your folders. Set up the protection once, and they only see your project and their tools.",
    "sandbox.setup": "Set up protection",
    "sandbox.setupHint":
      "Windows asks once for administrator rights. DEVwerft uses them to create two accounts that only agents work under. You will not see them when you sign in.",
    "sandbox.setupLimit":
      "On Windows, Rust and .NET cannot be compiled inside the protection. Turn it off for such projects.",
    "sandbox.settingUp": "Setting up the protection. This can take a few minutes …",
    "sandbox.removeSetup": "Remove setup",
    "sandbox.removeSetupHint": "Deletes the agents’ accounts again. After that, agents are only partly isolated.",
    "sandbox.removing": "Removing the accounts …",
    "sandbox.net": "Internet only for allowed addresses",
    "sandbox.netHint":
      "Agents then reach their model, the usual package registries and whatever you allow here. Everything else is blocked.",
    "sandbox.netMissing": "Internet access for agents cannot be restricted on this computer.",
    "sandbox.netStuck": "Agents will not start in this project until you turn the restriction off.",
    "sandbox.hosts": "Allowed addresses",
    "sandbox.host": "Another address, for example docs.rs",
    "sandbox.allow": "Allow",
    "sandbox.allowNamed": "Allow {host}",
    "sandbox.blocked": "Recently blocked",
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
