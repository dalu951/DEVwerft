# ADR-0020: Änderungen von Agenten abschnittsweise prüfen

- **Status:** angenommen (2026-12-19)
- **Kontext:** Agenten hinterlassen ihre Arbeit im Arbeitsverzeichnis. Bisher ließ sich das nur
  dateiweise bereitstellen (Git-Ansicht). Wer nur einen Teil einer Änderung will oder dem Agenten
  sagen möchte, was er anders machen soll, musste das außerhalb der App tun.
- **Entscheidung:**
  - **Neuer Bereich „Prüfen“** je Projekt. Er zeigt alle offenen Änderungen (Arbeitsverzeichnis
    gegenüber Index) als Abschnitte (Hunks). Jeder Abschnitt lässt sich annehmen, ablehnen oder
    kommentieren, auch per Tastatur (`j`/`k`, `a`, `r`, `c`).
  - **Annehmen = in den Index übernehmen.** Der Index ist der natürliche Ort für „geprüft und gut“;
    Angenommenes landet im nächsten Commit, die Git-Ansicht bleibt dafür zuständig. Zurücknehmen
    wendet den Abschnitt umgekehrt auf den Index an.
  - **Ablehnen = im Arbeitsverzeichnis zurücksetzen,** mit „Rückgängig“: Vor dem Ablehnen wird der
    Dateistand gemerkt und kann sofort zurückgeschrieben werden.
  - **Umsetzung mit libgit2** (`Repository::apply` mit `hunk_callback`), kein eigenes Patchen und
    kein System-git. Neue, gelöschte und binäre Dateien werden nur als Ganzes geprüft.
  - **Stabile Abschnitts-Kennung** aus Pfad und Zeileninhalt (FNV-1a), ohne Zeilennummern. So
    bleibt eine Kennung gültig, wenn davor etwas angenommen wird. Hat sich der Abschnitt
    inzwischen geändert, kommt `HunkNotFound` und die Oberfläche lädt neu.
  - **Kommentare** liegen in `.git/devwerft/review-notes.json`: lokal, nie committet, je Repo und
    Worktree. „Rückmeldung an den Agenten“ baut daraus eine nummerierte Aufgabe mit Datei, Zeile
    und Auszug, leert die Kommentare und legt die Aufgabe in einer freien Sitzung bereit.
- **Folgen:** Der Bereich ist die Grundlage für B4 (eingehende PRs prüfen): dieselbe Ansicht kann
  später Abschnitte eines PR-Diffs zeigen und Kommentare an den Git-Dienst statt an den Agenten
  schicken.
