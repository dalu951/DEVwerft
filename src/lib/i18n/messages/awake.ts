import { defineMessages } from "../core";

// Der Rechner bleibt wach, solange Agenten arbeiten.
export default defineMessages({
  de: {
    "awake.title": "Rechner beim Arbeiten wach halten",
    "awake.hint":
      "Solange Agenten arbeiten oder ein Bau vorgemerkt ist, schläft der Rechner nicht von selbst ein. Der Bildschirm darf ausgehen. Wartet alles auf dich oder läuft der Rechner auf Akku, darf er einschlafen.",
    "awake.on": "Bleibt gerade wach",
    "awake.battery": "Auf Akku ausgesetzt",
    "awake.failed": "Dein System lässt das gerade nicht zu. Schalte den Ruhezustand dort selbst aus, wenn lange gearbeitet wird.",
  },
  en: {
    "awake.title": "Keep the computer awake while working",
    "awake.hint":
      "While agents are working or a build is scheduled, the computer does not go to sleep on its own. The screen may turn off. If everything is waiting for you or the computer runs on battery, it may sleep.",
    "awake.on": "Staying awake right now",
    "awake.battery": "Paused on battery",
    "awake.failed": "Your system does not allow this right now. Turn off sleep there yourself for long work.",
  },
});
