# ADR-0020: Abgleich mit Remotes, Merge, Rebase und Konflikt-Editor

- **Status:** angenommen (2026-12-19)
- **Kontext:** Der Git-Bereich konnte bisher nur lokal arbeiten (Status, Commit, Branches).
  Für den Alltag fehlen Holen, Pull, Push, eine klare Anzeige „vor/hinter“, das Verwalten
  von Remotes sowie Merge und Rebase mit einer verständlichen Konfliktlösung.
- **Entscheidung:**
  - Neues Modul `git::sync` hinter `Repo`. **Netzwerk und Commit-Folgen** (fetch, push, merge,
    rebase, fortsetzen, abbrechen) laufen über das **installierte `git`**, wie schon der
    Release-Push (PR 18). So gelten SSH-Schlüssel, Agent, Hooks und eigene Einstellungen des
    Nutzers, und Rebase verhält sich exakt wie auf der Kommandozeile. Rückfragen sind
    abgeschaltet (`GIT_TERMINAL_PROMPT=0`, `GIT_EDITOR=true`), damit nichts hängen bleibt.
  - **Lesen und Remotes verwalten** (Stand, vor/hinter, laufender Vorgang, Konfliktfassungen,
    Remotes anlegen/ändern/umbenennen/entfernen) erledigt libgit2 direkt.
  - **Zugangsdaten:** Zeigt ein HTTPS-Remote auf einen unter „Dienste“ verbundenen Dienst,
    wird das Token aus dem Schlüsselbund nur für diesen einen Aufruf per Credential-Helper
    aus Umgebungsvariablen übergeben (gleicher Weg wie beim Release-Push). SSH bleibt beim Nutzer.
  - **Pull** = Holen des Upstream-Remotes plus Merge oder Rebase auf den Upstream. Die Art
    wählt der Nutzer (Standard: Rebase), damit Konflikte immer im selben Editor landen.
    Push ohne Upstream legt den Branch beim Standard-Remote an und trägt ihn als Upstream ein.
    Kein Force-Push.
  - **Konflikte:** Merge und Rebase laufen mit `merge.conflictStyle=diff3`. Der Kern zerlegt
    die Datei an den Markern in Abschnitte (eigene Fassung, Ursprung, eingehende Fassung) und
    liefert zusätzlich die ganzen Fassungen aus dem Index. Die Oberfläche lässt je Abschnitt
    wählen (meine, eingehende, beide, beide umgekehrt) und das Ergebnis frei bearbeiten;
    Binärdateien und gelöschte Dateien werden als ganze Fassung entschieden. Beim Rebase sind
    die Seiten passend beschriftet („Neue Basis“ / „Dein Commit“).
  - Solange ein Vorgang läuft, sind Pull, Push, Merge, Rebase und Commit gesperrt;
    Abbrechen stellt den Stand davor wieder her. Wird ein Rebase-Schritt nach der Lösung
    leer, wird er übersprungen.
  - Remote-Adressen, die mit `-` beginnen oder die Transporte `ext::`/`fd::` nutzen, werden
    abgelehnt.
- **Folgen:** `git` muss installiert sein (wie für den Release-Push). Die Konfliktansicht
  ist bewusst unabhängig von den parallelen Agenten (ADR-0019) und kann später auch dort
  und beim Cherry-pick (D2) genutzt werden.
