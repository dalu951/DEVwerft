# ADR-0098: Wer Branches wechselt, hat den Projektordner für sich

- **Status:** angenommen (2026-12-24), ergänzt ADR-0012, ADR-0019, ADR-0025, ADR-0039, ADR-0069, ADR-0077
  und ADR-0079
- **Kontext:** Version 0.1.3 lief als Ganzes in der echten App, mit nachgebautem Agenten. Jeder Bereich für
  sich hielt, im Zusammenspiel gingen vier Dinge schief:
  1. „Mein Produkt“, „Feature bauen“ und freie Sitzungen starteten nebeneinander im selben Ordner. „Mein
     Produkt“ sicherte die halbe Datei einer Sitzung und wechselte ihr den Branch weg, und Dateien einer
     Sitzung landeten im Commit einer Produktaufgabe.
  2. Stand „Feature bauen“ an einer Nutzungsgrenze und begann dann „Mein Produkt“, galt der halbfertige
     Branch als Hauptstand. Alle Aufgaben scheiterten an dessen roten Tests.
  3. Baute „Mein Produkt“, gingen parallele Agenten und Automationen von seinem Arbeitsbranch aus. Den gibt
     es nach der Übernahme nicht mehr, und ihre Arbeit ließ sich nie mehr übernehmen.
  4. Räumte „Mein Produkt“ den Branch eines unterbrochenen Ablaufs auf, fand dieser nach dem Fortsetzen
     nichts mehr zum Übergeben und endete als gescheitert.
- **Entscheidung:**
  - **Drei Arten, einen Ordner zu nutzen** (`project::Use`): `Alone` wechselt Branches und sichert alles
    („Mein Produkt“, „Feature bauen“, CI-Reparatur, Zurückgehen, Ändern per Klick). `Writes` ändert Dateien
    auf dem aktiven Branch (freie Sitzung, Übernehmen einer Arbeitskopie). `Reads` liest oder arbeitet in
    einer eigenen Kopie. `Alone` verträgt sich nur mit `Reads`. Mehrere freie Sitzungen bleiben erlaubt.
  - **Prüfen und Belegen in einem Schritt** (`Agents::claim`, `Agents::hold`), bevor sich etwas ändert.
    Lehnt DEVwerft ab, bleiben Verlauf, Plan und Dateien, wie sie waren, und die Meldung sagt, wer arbeitet.
    Es zählt das Repository: Ein Unterordner gehört dazu, eine Arbeitskopie nicht.
  - **Was von selbst weitergeht, wartet:** Ein Wunsch wird immer angenommen und beginnt, sobald Platz ist.
    „Mein Produkt“ sagt so lange, worauf es wartet. Vorgemerktes rückt um eine Minute nach hinten. Wartet
    eine Nachricht in der Schlange einer Sitzung, bleibt sie dort.
  - **Ein neues Produkt beginnt auf dem Hauptbranch.** Steht das Projekt auf einem Arbeitsbranch von
    DEVwerft, sichert `prepare` die offene Arbeit dort und wechselt. Ist der Hauptbranch nicht eindeutig,
    entscheidet der Mensch.
  - **Arbeitskopien gehen vom geprüften Stand aus** (`journey::steady_branch`), solange „Mein Produkt“ auf
    einem Arbeitsbranch steht. Fehlt der Ausgangs-Branch einer Kopie, gilt der aktive. Das hilft auch
    Kopien, die schon feststecken.
  - **Ein Ablauf löst Zwischenstände wieder auf**, die „Mein Produkt“ auf seinem Branch gesichert hat.
- **Verworfen:**
  - *Jeden Agenten in eine eigene Kopie schicken:* sauber, ändert aber, was „freie Sitzung“ heißt: Der Mensch
    will die Änderungen sofort in seinem Ordner sehen.
  - *Nur warnen:* Wer nicht programmiert, kann das Risiko nicht einschätzen.
  - *Auch freie Sitzungen untereinander sperren:* Sie wechseln keine Branches, und manche nutzen das bewusst.
- **Grenzen:** Die Belegung gilt für DEVwerft selbst. Wer im Terminal oder im Editor den Branch
  wechselt, während gebaut wird, kommt dem Agenten weiter in die Quere. Unter „Git“ geht das seit
  [ADR-0099](0099-unterbrochenes-nach-dem-neustart.md) nicht mehr. Wird der Ausgangs-Branch einer Kopie
  gelöscht, ohne übernommen zu sein, bringt ihre Übernahme auch dessen Commits mit; die Kopie zeigt sie an.
- **Folgen:** Ein neuer Startweg, der im Projektordner schreibt, geht über `Agents::claim` und wählt eine `Use`.
  `Agents::started` ist nur für Agenten, die lesen oder in einer eigenen Kopie arbeiten.
