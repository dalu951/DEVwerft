# ADR-0108: Produkte gemeinsam benutzen, neue Konten nur mit Einladung

- **Status:** angenommen (2026-12-24), ergänzt ADR-0053 und ADR-0064. Rechte und Kontosperre kamen mit ADR-0143
- **Kontext:** „Eine Einkaufsliste für meine Familie“ ging mit dem Baustein „Anmeldung“ nicht: Jeder Eintrag
  gehörte genau einem Konto, und wer Einträge mit Absicht teilte, bekam dafür einen Fund des
  Fremdenblicks. Zugleich konnte sich jeder ein Konto anlegen, der die Adresse kannte. Ein vergessenes
  Passwort ersetzte nur ein Befehl auf dem Server.
- **Entscheidung:**
  - **Alles gehört einer Gruppe.** Jedes Konto bekommt einen eigenen Bereich „Nur für mich“, das ist eine
    Gruppe mit einem Mitglied, in die niemand eingeladen werden kann. Weitere Gruppen legt jeder selbst an.
    So gibt es für Privates und Geteiltes ein einziges Muster: Jede Tabelle nennt ihre Gruppe, jede Abfrage
    prüft die Mitgliedschaft. Zwei Muster nebeneinander wären die Stelle, an der ein Agent eines vergisst.
  - **Einladungslink:** Wer eine Gruppe verwaltet, erstellt einen Link. Er gilt sieben Tage und für
    höchstens 20 Menschen, damit einer für den Familienchat reicht. Je Gruppe gilt nur der neueste, und wer
    jemanden entfernt, macht ihn ungültig. Der Code steht hinter dem `#` der Adresse und kommt so in kein
    Serverprotokoll, in der Datenbank liegt nur seine Prüfsumme.
  - **Ohne Einladung kein Konto.** Ausnahme ist das allererste Konto auf dem eigenen Rechner. Auf einem
    Server wäre das ein Wettlauf mit Fremden, dort holt der Betreiber den Link mit
    `node server/invite.js`. Wer offene Anmeldung will, setzt `OPEN_SIGN_UP=yes`.
  - **Neues Passwort per Link:** Der Betreiber, also das Konto aus einem dieser beiden Wege, erstellt in der
    App einen Link, der 24 Stunden und einmal gilt, und gibt ihn selbst weiter. Das alte Passwort gilt, bis
    der Link benutzt wird. E-Mails verschickt die App weiterhin nicht.
  - **Löschen und Gehen:** Geteiltes gehört der Gruppe und bleibt, wenn ein Mitglied geht. Verlässt die
    letzte Person mit Verwaltung die Gruppe, übernimmt, wer am längsten dabei ist. Geht der Letzte,
    verschwindet die Gruppe mit ihren Einträgen, die Seite sagt das vorher.
  - **Die Probe versteht Gruppen (`stranger::trial`):** Sie nimmt ein Mitglied in die Gruppe des
    Testeintrags auf und lässt ein weiteres Konto draußen. Ein Fund ist, was das Konto draußen erreicht.
    Gruppen erkennt sie an der Datenbank: eine Tabelle, in der jedes Paar aus Konto und etwas Drittem nur
    einmal vorkommt. So klappt es auch bei Gruppen, die ein Agent selbst gebaut hat. Nebenbei hält sie fest,
    ob ein Konto ohne Einladung entsteht. Brauchen Konten eine, startet sie das Produkt für die Testkonten
    noch einmal mit `OPEN_SIGN_UP=yes`.
- **Bestehende Produkte** bleiben, wie sie sind: Der Baustein wird beim Anlegen kopiert. Die Probe behandelt
  sie wie bisher, und vor dem Veröffentlichen steht nur bei ihnen, dass sich jeder ein Konto anlegen kann.
- **Verworfen:**
  - *Einträge mit Besitzer und zusätzlicher Freigabe:* zwei Bedingungen in jeder Abfrage, und mit dem Konto
    der Mutter verschwände die Einkaufsliste der Familie.
  - *Einladung per E-Mail:* braucht einen Dienst, ein Konto dort und eine weitere Stelle, die Adressen kennt.
  - *Nur der Betreiber lädt ein:* sicherer, aber dann müsste er jede Gruppe der anderen kennen.
- **Grenzen:** Wer den Link hat, kommt hinein, auch wenn er weitergeleitet wurde. Mitglieder sehen die
  E-Mail-Adressen der anderen in ihrer Gruppe. Der Betreiber kann mit einem Link für ein neues Passwort in
  ein fremdes Konto, das konnte er auf seinem Server schon immer. Rechte innerhalb einer Gruppe, etwa nur
  lesen, gibt es nicht. Fremde Konten sperren kann der Betreiber in der App nicht.
