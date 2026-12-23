import { defineMessages } from "../core";

// Nachsteuern, während der Agent arbeitet (ADR-0070).
export default defineMessages({
  de: {
    "queue.next": "Danach dran",
    "queue.paused": "Wartet noch",
    "queue.pausedHint": "Diese Nachrichten hat der Agent noch nicht bekommen.",
    "queue.send": "Jetzt senden",
    "queue.add": "Einreihen",
    "queue.say": "Sofort sagen",
    "queue.placeholder": "Noch etwas? Schreib es auf, während der Agent arbeitet.",
    "queue.hint": "„Einreihen“: kommt nach diesem Auftrag dran.",
    "queue.hintSay": "„Einreihen“: kommt nach diesem Auftrag dran. „Sofort sagen“: Der Agent liest es nach seinem nächsten Schritt.",
    "queue.said": "Der Agent liest es gleich",
    "queue.up": "Früher: {text}",
    "queue.down": "Später: {text}",
    "queue.edit": "Ändern",
    "queue.remove": "Entfernen: {text}",
  },
  en: {
    "queue.next": "Up next",
    "queue.paused": "Still waiting",
    "queue.pausedHint": "The agent has not received these messages yet.",
    "queue.send": "Send now",
    "queue.add": "Queue",
    "queue.say": "Tell it now",
    "queue.placeholder": "Anything else? Write it down while the agent is working.",
    "queue.hint": "“Queue”: its turn comes after this task.",
    "queue.hintSay": "“Queue”: its turn comes after this task. “Tell it now”: the agent reads it after its next step.",
    "queue.said": "The agent will read it shortly",
    "queue.up": "Earlier: {text}",
    "queue.down": "Later: {text}",
    "queue.edit": "Edit",
    "queue.remove": "Remove: {text}",
  },
});
