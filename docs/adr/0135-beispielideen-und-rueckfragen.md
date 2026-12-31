# ADR-0135: Beispielideen, und Fragen nur bei vagen Ideen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039 und ADR-0064
- **Kontext:** „Mein Produkt“ beginnt mit einem leeren Feld. Wer keine Idee formulieren kann, kommt nicht los. Der
  Agent durfte danach immer höchstens drei Fragen stellen: für „etwas für meinen Verein“ zu wenig, und auch wer
  alles gesagt hatte, bekam oft welche.
- **Optionen:** Beispiele von einem Agenten erfinden lassen (kostet Zeit und Geld, bevor etwas beginnt, und verspricht
  womöglich, was die Bausteine nicht können) · ein Formular mit Pflichtfeldern (nimmt die Leichtigkeit) · die App
  misst selbst, wie klar eine Idee ist, etwa an der Länge (irrt oft) · eine feste Liste, und der Agent urteilt
- **Entscheidung:**
  - **Zwölf feste Beispielideen,** je vier aus Familie, Verein und kleinem Betrieb. `src/lib/exampleIdeas.json` nennt
    zu jeder den Baustein und was er dafür mitbringen muss, die Texte stehen in `i18n/messages/examples.ts`.
  - **Tests wachen darüber:** `example_ideas.rs` legt je Idee den Baustein an und sucht darin die nötigen Teile.
    `examples.test.ts` lehnt Texte ab, die mehr versprechen, etwa Fotos oder E-Mails.
  - **Eigene Worte bleiben:** Die Beispiele stehen nur da, solange das Feld leer ist oder ein unverändertes
    Beispiel enthält.
  - **Der Agent urteilt, wie klar die Idee ist.** Sagt sie, wer das Produkt benutzt und was er damit tut, soll er nichts
    fragen. Sonst sind es bis zu fünf Fragen, die wichtigste zuerst.
  - **Jede Frage hat eine gültige Vorauswahl.** Der Kern entfernt doppelte Fragen und Möglichkeiten und Fragen, bei
    denen es nichts zu wählen gibt. Die Empfehlung zeigt danach noch auf dieselbe Antwort.
  - **„Fragen überspringen“ gilt für alle auf einmal** und lässt sich zurücknehmen. Es gilt dann die Empfehlung.
  - **Wer das Bild ändern lässt, behält seine Antworten.** Sie gehen mit dem Änderungswunsch an den Agenten.
- **Grenzen:** Ob eine Idee klar ist, entscheidet das Modell. Die App erzwingt nur die Höchstzahl. Welche Ablage es zu
  einer Beispielidee wählt, bleibt auch seine Sache. Beides ist nicht mit einem echten Modell erprobt.
- **Folgen:** Kann ein Baustein mehr, dürfen Beispiele das nutzen; die Sperrliste in `examples.test.ts` wird dann kürzer.
