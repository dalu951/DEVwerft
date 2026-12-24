# ADR-0103: Pausen und wartende Produkte stehen sofort am Handy

- **Status:** angenommen (2026-12-24), ergänzt ADR-0078, ADR-0079 und ADR-0101
- **Kontext:** Hielt eine Nutzungsgrenze die Arbeit an, sah man am Handy nur eine beendete Sitzung. Ob und
  wann sie von selbst weitergeht, stand allein am Rechner. Dass „Mein Produkt“ auf eine Antwort wartet,
  erfuhr das Handy erst, wenn jemand den Reiter wechselte.
- **Optionen:** das Handy regelmäßig nachfragen lassen (kostet Akku und kommt trotzdem zu spät) · eine neue
  Nachricht des Rechners (trennt ältere Handys, die sie nicht kennen) · neue Felder in den Nachrichten, die
  jedes Handy kennt, und der Rechner schickt sie von selbst
- **Entscheidung:**
  - **Der Rechner meldet Neues von selbst.** `DesktopState::news` zählt mit, wenn sich Pausen oder wartende
    Produkte ändern. Jede Verbindung schickt dann `Status` oder `Projects`, mit denselben Rechten wie auf
    Nachfrage. Verglichen wird im Takt des Posteingangs, der bei jeder Änderung ohnehin nachsieht.
  - **`DesktopStatus::paused`** nennt, was an einer Grenze wartet: Vorgemerktes mit Uhrzeit und Offenes aus
    dem Posteingang. `ProjectBrief::product_resumes` nennt die Uhrzeit für „Mein Produkt“.
  - **„Jetzt weiter“** ist die Anfrage `Ask::Resume` und braucht die Freigabe für Nachrichten
    (`Ability::FollowUp`). Der Rechner macht genau die angehaltene Arbeit weiter, vorsichtig, mit
    Rückfragen und im Budget. Erst wenn alles dafür bereit ist, fällt die Vormerkung weg, sonst liefe
    die Arbeit doppelt.
  - **Wer es sieht:** Pausen stehen wie laufende Sitzungen in der Übersicht, jedes gekoppelte Handy sieht sie.
    „Mein Produkt“ erscheint nur, wenn es freigegeben ist.
  - **Vormerken und Absagen** bleiben am Rechner. Die Karte sagt, dass früheres Weitermachen die Vormerkung
    aufhebt.
- **Grenzen:** „Mein Produkt“ geht vom Handy aus nicht vorzeitig weiter, dort steht nur die Uhrzeit. Ohne
  Verbindung meldet das Handy nichts, dafür gibt es den Hinweis über ntfy (ADR-0062). Scheitert der Agent
  nach „Jetzt weiter“ gleich beim Start, steht die Arbeit am Handy als fehlgeschlagen und nicht mehr als
  Pause. Ältere Handys übergehen die neuen Felder, ältere Rechner schicken sie nicht.
- **Folgen:** Was das Handy ohne Nachfrage wissen soll, kommt als Feld in `Status` oder `Projects` und wird
  in `SessionFeed::look_again` verglichen.
