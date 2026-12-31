import { defineMessages } from "../core";

// Versteckte Stellen in Issues, Pull Requests und Protokollen (ADR-0046).
export default defineMessages({
  de: {
    "foreign.title": { one: "1 versteckte Stelle entfernt", other: "{count} versteckte Stellen entfernt" },
    "foreign.hint": "Das ist beim Lesen leicht zu übersehen oder gar nicht sichtbar. Der Agent hat es nicht bekommen.",
    "foreign.source.issue": "Issue",
    "foreign.source.pull-request": "Pull Request",
    "foreign.source.comment": "Kommentar",
    "foreign.source.ci-log": "CI-Protokoll",
    "foreign.source.knowledge": "Wissen",
    "foreign.source.commits": "Commits",
    "foreign.source.page": "Seite des Produkts",
    "foreign.source.guide": "Umstiegsanleitung",
    "foreign.source.agent": "Agent",
    "foreign.source.care": "Repo-Pflege",
    "foreign.source.report": "Rückmeldung",
    "foreign.kind.text": "versteckter Text",
    "foreign.kind.characters": "unsichtbare Zeichen",
  },
  en: {
    "foreign.title": { one: "1 hidden passage removed", other: "{count} hidden passages removed" },
    "foreign.hint": "This is easy to miss or not visible at all when reading. The agent did not receive it.",
    "foreign.source.issue": "Issue",
    "foreign.source.pull-request": "Pull request",
    "foreign.source.comment": "Comment",
    "foreign.source.ci-log": "CI log",
    "foreign.source.knowledge": "Knowledge",
    "foreign.source.commits": "Commits",
    "foreign.source.page": "Page of the product",
    "foreign.source.guide": "Upgrade guide",
    "foreign.source.agent": "Agent",
    "foreign.source.care": "Repo care",
    "foreign.source.report": "Report",
    "foreign.kind.text": "hidden text",
    "foreign.kind.characters": "invisible characters",
  },
});
