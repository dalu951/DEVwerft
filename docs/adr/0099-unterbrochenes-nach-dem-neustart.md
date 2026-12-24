# ADR-0099: Nach einem Neustart steht da, was unterbrochen wurde

- **Status:** angenommen (2026-12-24), ergänzt ADR-0039, ADR-0062, ADR-0079 und ADR-0098
- **Kontext:** Beim Durchspielen von 0.1.3 fielen drei Lücken auf, alle in der echten App nachgestellt:
  1. Endete DEVwerft mitten in der Arbeit, stand danach nichts unter „Wartet auf dich“. Eine offene Freigabe
     war spurlos weg, auch im Verlauf. Dass etwas unterbrochen war, zeigte sich erst beim Öffnen.
  2. In der Pause an einer Nutzungsgrenze konnte man „Mein Produkt“ nur anhalten und dann weiterlaufen
     lassen. Wer sein Kontingent erweitert hatte, fand den Weg nicht.
  3. Unter „Git“ ließ sich der Branch wechseln, während „Mein Produkt“ oder „Feature bauen“ baute. Der Agent
     schrieb dann auf dem falschen Branch weiter.
- **Entscheidung:**
  - **Der Start räumt auf.** Bevor irgendein Agent läuft, geht DEVwerft die Verläufe durch
    (`history::recover`). Was dort noch als laufend steht, brach ab: Es wird als unterbrochen gespeichert und
    einmal gemeldet, bei einer offenen Frage oder Freigabe mit dem Hinweis, worauf der Agent wartete. Erst
    melden, dann speichern: Bricht der Start dazwischen ab, kommt die Meldung beim nächsten Mal, nicht nie.
  - **Beantworten lässt sich die alte Freigabe nicht**, denn der Agent, der fragte, läuft nicht mehr. Der
    Eintrag führt zur Arbeit, dort geht es mit „Jetzt fortsetzen“ weiter, und der Agent fragt neu.
  - **Fragen und Antworten stehen sofort auf der Platte**, nicht erst am Ende eines Laufs.
  - **Beenden ist kein Scheitern.** Beim Beenden stoppt DEVwerft alle Agenten. Was deren Ende danach noch
    meldet, zählt nicht (`sandbox::ending`). Sonst stünde je nach Zeitpunkt „nicht geschafft“ im Verlauf.
  - **„Mein Produkt“ wird nicht gemeldet**, es geht nach dem Start von selbst weiter. Auch gelöschte
    Arbeitskopien und Arbeit, die älter als 30 Tage ist, bleiben still.
  - **„Jetzt weiter“ in der Pause**, am Rechner und am Handy. Ist die Grenze noch da, beginnt die nächste Pause.
  - **„Git“ meldet sich an wie jeder andere** (ADR-0098): Wechseln, Pull, Merge, Rebase, Cherry-Pick,
    Abhängigkeiten aktualisieren und Versionen anlegen brauchen den Ordner für sich (`Use::Alone`). Commit,
    Verwerfen, Stash und Konflikte lösen gelten als Schreiben (`Use::Writes`) und gehen neben einer freien
    Sitzung. Ansehen, Bereitstellen, Holen, Push und einen Branch nur anlegen geht immer.
- **Verworfen:**
  - *Unterbrochenes von selbst fortsetzen:* kostet Kontingent, ohne dass es jemand will (ADR-0079).
  - *Nur warnen, wenn während des Baus der Branch wechselt:* Wer nicht programmiert, kann das Risiko nicht
    einschätzen.
- **Grenzen:**
  - Im Terminal und im Editor lässt sich der Branch weiter wechseln.
  - Läuft eine freie Sitzung, die schreiben darf, wartet auch der eigene Branchwechsel auf ihr Ende.
  - Abläufe, die das Handy startet, haben keinen Verlauf und erscheinen deshalb nicht.
  - Nach einem Absturz kann ein Agent unter Linux und macOS noch kurz weiterlaufen (ADR-0050).
- **Folgen:** Ein neuer Befehl, der am Projektordner etwas ändert, belegt ihn mit `commands::git::occupy`. Neue
  Arbeit mit eigenem Tagebuch braucht ein `recover` und einen Aufruf in `commands::resume::recover`.
