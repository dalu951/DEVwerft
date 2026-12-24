import { defineMessages } from "../core";

// Auswahlfragen in einfachen Worten erklären (ADR-0107).
export default defineMessages({
  de: {
    "explain.open": "Einfach erklären",
    "explain.openLabel": "Einfach erklären: {question}",
    "explain.close": "Erklärung ausblenden",
    "explain.closeLabel": "Erklärung ausblenden: {question}",
    "explain.busy": "Dein Agent sucht einfache Worte. Das dauert meist unter einer Minute.",
    "explain.retry": "Noch einmal versuchen",
    "explain.good": "Passt gut",
    "explain.mind": "Bedenke",
    "explain.unsure": "Wenn du unsicher bist",
    "explain.note": "Von deinem Agenten geschrieben. Die Entscheidung triffst du oben.",
    "explain.agentKind": "Erklärung",
  },
  en: {
    "explain.open": "Explain simply",
    "explain.openLabel": "Explain simply: {question}",
    "explain.close": "Hide explanation",
    "explain.closeLabel": "Hide explanation: {question}",
    "explain.busy": "Your agent is looking for simple words. This usually takes less than a minute.",
    "explain.retry": "Try again",
    "explain.good": "Good fit",
    "explain.mind": "Keep in mind",
    "explain.unsure": "If you are unsure",
    "explain.note": "Written by your agent. You make the decision above.",
    "explain.agentKind": "Explanation",
  },
});
