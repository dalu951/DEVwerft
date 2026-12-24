# ADR-0101: Arbeitskopien und Handy richten sich nach dem wirklichen Stand

- **Status:** angenommen (2026-12-24), ergänzt ADR-0019, ADR-0026, ADR-0076 und ADR-0078
- **Kontext:** Beim Durchspielen von 0.1.3 in der echten App verließ sich DEVwerft an zwei Stellen auf
  einen Stand, der nicht mehr stimmte:
  - **Parallele Agenten.** Legte ein Agent in seiner Arbeitskopie einen eigenen Branch an, verschwand
    die Kopie samt Arbeit aus „Parallel“. Ließ er einen Merge im Konflikt stehen, scheiterte das
    Übernehmen mit rohem Text von Git. „Lösung wählen“ zeigte nichts, weil in der Kopie gar kein Merge
    lief. Zwei Übernahmen kurz hintereinander hielten sich gegenseitig für ungesicherte Änderungen.
  - **Handy.** War es kurz weg, blieb eine Rückfrage offen, die am Rechner längst beantwortet war, und
    ein Feature stand auf einem alten Schritt. Beendete jemand DEVwerft, zeigte das Handy noch eine
    halbe Minute „Verbunden“.
- **Optionen:** Agenten im Auftrag verbieten, den Branch zu wechseln (hält sich nicht jeder daran) ·
  alles vom Agenten-Branch übernehmen, egal woher er stammt (brächte fremde Arbeit mit) · verpasste
  Ereignisse am Rechner je Handy aufheben (wächst unbegrenzt) · den Stand beim Verbinden abgleichen
- **Entscheidung:**
  - **Eine Arbeitskopie bleibt unsere,** solange es ihren Branch `devwerft/…` gibt oder ihr Branch
    unsere Aufgabe trägt. Vor Sichern und Übernehmen holt `git::Repo` Arbeit von einem anderen Branch
    auf den eigenen, aber nur, wenn sie auf ihm aufbaut. Sonst sagt DEVwerft, was der Agent tun soll.
    Branches, die der Agent angelegt hat, löscht die App nie.
  - **Offene Konflikte in der Kopie** meldet `Copies::merge` als Konflikt. „Lösung wählen“ beginnt den
    Merge in der Kopie, wenn dort keiner läuft. Der Projektordner bleibt dabei unberührt.
  - **Übernahmen in dasselbe Projekt** laufen nacheinander.
  - **Der Stand schlägt die Ereignisse.** Mit jedem `Status` schließt das Handy Rückfragen, die der
    Rechner nicht mehr offen hat. `SessionSummary::progress` nennt je Schritt eines Ablaufs den letzten
    Stand. Verpasst eine Verbindung Ereignisse, schickt der Rechner den Stand von selbst.
  - **Beim Beenden** trennt der Rechner die Verbindung, wartet darauf aber höchstens eine Sekunde.
- **Grenzen:** Stürzt der Rechner ab oder verliert er das Netz, merkt das Handy es weiter erst nach
  etwa 30 Sekunden. Was ein Agent in einer freien Sitzung schrieb, während das Handy weg war, zeigt es
  nur mit freigegebenem Verlauf. Trägt ein Agent Konfliktzeichen mit `git add` ein, gelten sie als
  gelöst. Ältere Handys und Rechner arbeiten zusammen wie bisher.
- **Folgen:** Neue Ereignisse, die am Handy etwas offen lassen, brauchen ein Gegenstück im Stand, sonst
  bleiben sie nach einer Pause stehen.
