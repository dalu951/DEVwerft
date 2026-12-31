# ADR-0116: Der Rechner bleibt wach, solange Agenten arbeiten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0062 und ADR-0098
- **Kontext:** Ein Produkt zu bauen dauert oft über eine Stunde, und dafür soll niemand dabeisitzen. Ohne
  Eingabe schlafen viele Rechner aber nach einer Weile ein, und der Bau steht. Das Handbuch sagte nur, der
  Rechner müsse an sein.
- **Optionen:** Hinweis im Handbuch (hilft erst nach der ersten verlorenen Nacht) · ein fertiges Crate (eine weitere
  Abhängigkeit für wenige Aufrufe, und unter Linux kommt es genau auf die Wahl des Dienstes an) · ein Schalter, den der
  Mensch vor jedem Lauf umlegt (wird vergessen, auch beim Ausschalten) · eine Sperre, die den laufenden Agenten folgt
- **Entscheidung:**
  - **Die Sperre folgt der Liste der laufenden Agenten** (`Agents::working`). Dort meldet sich jeder Startweg ohnehin
    an (ADR-0098), neue Wege sind damit von selbst dabei. „Modelle vergleichen“, Fehlersuche und Testprobe stehen
    nicht in der Seitenleiste und melden sich mit `Agents::hold` an.
  - **Warten auf den Menschen zählt nicht als Arbeit.** Eine Sitzung mit offener Frage oder Freigabe hält den Rechner
    nicht wach. Abläufe und „Mein Produkt“ melden sich ab, wenn sie den Menschen brauchen.
  - **Nur das Einschlafen aus Untätigkeit wird verhindert.** Der Bildschirm geht aus wie immer. Deckel zu und
    Schlafenlegen von Hand bleiben die Entscheidung des Menschen.
  - **Auf Akku gilt die Sperre nicht,** sonst ist er morgens leer. Bei laufender Arbeit wird alle 20 Sekunden
    nachgesehen.
  - **Zehn Sekunden Nachlauf.** Zwischen zwei Schritten ist kurz niemand angemeldet. Saß lange niemand am Rechner,
    schliefe er genau dann ein.
  - **Das Betriebssystem räumt auf, nicht die App.** Windows: `PowerCreateRequest`, endet mit dem Prozess. macOS:
    `caffeinate -i -w <Prozess>`, endet mit der App. Linux: eine D-Bus-Sperre, endet mit der Verbindung. So bleibt
    auch nach einem Absturz nichts liegen.
  - **Linux fragt den, der den Rechner schlafen legt:** erst `org.gnome.SessionManager` (GNOME, Cinnamon, MATE), dann
    `org.freedesktop.PowerManagement` (KDE, Xfce, LXQt), zuletzt systemd-logind. Dort nur `idle`, denn `sleep` hielte
    auch den Menschen auf. Und es kommt zuletzt, weil KDE bei `idle` auch den Bildschirm anlassen kann.
  - **Eingeschaltet von Anfang an,** abschaltbar unter „Einrichtung“. Der Schalter zeigt auch, ob der Rechner gerade
    wach bleibt oder warum nicht.
  - **Nach dem Aufwachen neu:** Windows beendet Sperren, wenn der Mensch den Rechner schlafen legt. Fehlt zwischen
    zwei Blicken Zeit, wird die Sperre neu gesetzt.
- **Grenzen:** In der Pause an einer Nutzungsgrenze arbeitet niemand, der Rechner darf dann einschlafen. Die Arbeit
  geht weiter, sobald er wieder wach ist. Agenten, die jemand selbst im Terminal startet, kennt die Liste nicht.
  Arbeitet ein Agent neben einer offenen Frage noch weiter, gilt das als Warten. Fragen Wächter und Repo-Pflege nur
  kurz etwas ab, halten sie den Rechner nicht wach. Ohne passenden Dienst (manche schlanke Linux-Oberfläche) bleibt
  nur der Hinweis am Schalter.
- **Folgen:** Lange Hintergrundarbeit, die sich nicht als Agent anmeldet, nimmt `Agents::hold` mit `Use::Reads`. Wer
  auf den Menschen wartet, meldet sich ab oder erscheint in `SessionFeed::asking`.
