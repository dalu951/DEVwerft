import { defineMessages } from "../core";

// Bilder und Dateien an Aufträgen (ADR-0065).
export default defineMessages({
  de: {
    "attach.label": "Bilder und Dateien",
    "attach.add": "Datei anhängen",
    "attach.hint": "Oder Bildschirmfoto einfügen und Dateien hierher ziehen.",
    "attach.drop": "Zum Anhängen loslassen",
    "attach.remove": "{name} entfernen",
    "attach.busy": "Wird angehängt …",
    "attach.local": "Bleibt auf diesem Rechner, nur der Agent bekommt es. Ins Projekt kommt nichts davon von selbst.",
    "attach.tooMany": "Mehr als {max} Dateien gehen nicht auf einmal.",
    "attach.checking": "DEVwerft prüft kurz mit einem Beispielbild, ob {model} Bilder versteht …",
    "attach.blind":
      "{model} versteht keine Bilder. Der Agent bekommt nur den Dateinamen. Beschreibe im Text, was zu sehen ist, oder wähle einen anderen Agenten.",
    "attach.unclear": "Es ließ sich nicht klären, ob {model} Bilder versteht.",
    "attach.again": "Noch einmal prüfen",
    "attach.agentsModel": "Ob Bilder ankommen, hängt vom Modell ab, das in {agent} eingestellt ist.",
    "attach.binary": "{names}: Diesen Dateityp können Agenten meist nicht lesen. Speichere ihn besser als PDF, Text oder PNG.",
    "attach.entry": "Angehängt: {names}",
  },
  en: {
    "attach.label": "Images and files",
    "attach.add": "Attach file",
    "attach.hint": "Or paste a screenshot and drag files here.",
    "attach.drop": "Drop to attach",
    "attach.remove": "Remove {name}",
    "attach.busy": "Attaching …",
    "attach.local": "Stays on this computer, only the agent gets it. Nothing is added to the project by itself.",
    "attach.tooMany": "You can attach at most {max} files at once.",
    "attach.checking": "DEVwerft is checking with a sample image whether {model} understands images …",
    "attach.blind":
      "{model} does not understand images. The agent only gets the file name. Describe what it shows in your text, or choose another agent.",
    "attach.unclear": "DEVwerft could not find out whether {model} understands images.",
    "attach.again": "Check again",
    "attach.agentsModel": "Whether images arrive depends on the model that is set in {agent}.",
    "attach.binary": "{names}: Agents usually cannot read this file type. Better save it as PDF, text or PNG.",
    "attach.entry": "Attached: {names}",
  },
});
