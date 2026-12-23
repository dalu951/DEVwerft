# Mitmachen

*English below.*

Danke, dass du DEVwerft besser machen willst. Fehlerberichte, Ideen, Übersetzungen und Code sind willkommen.

## Fehler und Ideen

Öffne ein Issue und nutze die passende Vorlage. Schau vorher kurz, ob es das Thema schon gibt. Sicherheitslücken meldest du bitte nicht öffentlich, sondern wie in [SECURITY.md](SECURITY.md) beschrieben.

## Code

1. Bei größeren Änderungen erst ein Issue öffnen, damit wir uns über den Weg einig sind.
2. Repository forken und einen Branch anlegen.
3. Aufbau, Befehle, Regeln und Gewohnheiten stehen in [AGENTS.md](AGENTS.md). Sie gelten für Menschen und Agenten gleichermaßen.
4. Erst ein Test, der scheitert, dann die Umsetzung.
5. Alle Prüfungen aus AGENTS.md laufen lassen und einen Pull Request gegen `main` öffnen.

Du darfst mit KI-Agenten arbeiten. Verantwortlich für die Änderung bist du: Lies sie vorher selbst durch.

Kommentare, Doku und Commits sind auf Deutsch. Wenn du kein Deutsch sprichst, schreib auf Englisch, wir übersetzen beim Zusammenführen.

## Texte und Handbuch

Texte der Oberfläche liegen in `src/lib/i18n/messages`, das Handbuch in [docs/handbuch](docs/handbuch/README.md). Beides gibt es immer auf Deutsch und Englisch, Tests achten darauf.

## Lizenz

Mit deinem Beitrag stimmst du zu, dass er unter der [MIT-Lizenz](LICENSE) steht.

---

# Contributing

Thank you for helping to improve DEVwerft. Bug reports, ideas, translations and code are welcome, in English or German.

- **Bugs and ideas:** open an issue with the matching template. Please report vulnerabilities privately, see [SECURITY.md](SECURITY.md).
- **Code:** open an issue first for larger changes. [AGENTS.md](AGENTS.md) (in German) lists structure, commands and rules. Write a failing test first, run all checks, then open a pull request against `main`.
- **AI agents** are fine. You are responsible for the change, so read it yourself first.
- **Language:** code comments, docs and commits are in German. If you don't speak German, write in English and we translate when merging. Interface texts and the handbook always exist in both languages.
- **License:** your contribution is licensed under [MIT](LICENSE).
