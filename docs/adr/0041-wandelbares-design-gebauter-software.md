# ADR-0041: Wandelbares Design der gebauten Software

- **Status:** angenommen (2026-12-22), ergänzt ADR-0012, ADR-0020 (Terminal) und ADR-0037
- **Kontext:** Wer mit Devwerft baut, soll das Aussehen seiner Software frei wählen und später
  leicht ändern können, auch ohne Vorkenntnisse. Bisher trugen Vorlagen und Agenten Farben und
  Schriften fest in den Code ein. Jeder Wechsel war damit ein Umbau.
- **Entscheidung:**
  - **Eine Quelle je Projekt:** `design/design.json` hält wenige verständliche Regler (Stil,
    Hauptfarbe, Schriften, Ecken, Abstände, Schatten, Bewegung, hell/dunkel …). Daraus erzeugt
    `devwerft_core::design` die Dateien `design/tokens.css` (CSS-Variablen) und
    `design/tokens.json` (offenes Format der Design Tokens Community Group, Fassung 2025.10) für
    alles ohne CSS. Die Dateien liegen sichtbar im Projekt und nicht in `.devwerft/`, damit jeder
    Agent und jeder Mensch sie findet.
  - **Lesbarkeit ist eingebaut:** Abstufungen entstehen in OKLCH, alle vorgesehenen Paare aus Text
    und Fläche erreichen mindestens 4,5:1 (WCAG AA), hell wie dunkel. Tests prüfen das für alle
    Stile mit schwierigen Farben. Eigene Werte (`overrides`) dürfen davon abweichen, dann warnt die
    Oberfläche.
  - **Agenten:** Ein markierter Abschnitt in der `AGENTS.md` nennt die Regeln. Der Feature-Ablauf
    hängt sie über `design::brief` zusätzlich an Plan, Umsetzung und Review, unabhängig vom
    Harness. Ändert ein Agent die Wahl, zieht der Ablauf die erzeugten Dateien vor den Prüfungen
    nach. Eine ungültige Design-Datei gilt als fehlgeschlagene Prüfung.
  - **Nichts geht verloren:** Werte, die jemand direkt in der `tokens.css` ändert, wandern in die
    `overrides`. Was sich nicht übernehmen lässt, wird gemeldet und nicht überschrieben. Eigene
    Regeln außerhalb des markierten Abschnitts bleiben stehen.
  - **Speichern ist ein eigener Commit** mit nur den Design-Dateien. Offene Änderungen bleiben
    offen, der Feature-Ablauf findet ein sauberes Projekt vor, und frühere Designs kommen aus der
    Git-Historie zurück. Während eines Merges oder ohne Branch wird nur geschrieben.
  - **Oberfläche:** Bereich „Design“ mit Stilen, Reglern und Live-Vorschau an einer Beispielseite
    oder der laufenden App. Was Regler nicht ausdrücken (Aufbau, Anordnung), geht als Wunsch in
    eigenen Worten an einen Agenten. Fest eingetragene Farben werden gezählt, ein Agent kann sie
    umstellen.
  - **Neue Projekte:** „Leer“ und „Statische Webseite“ starten mit Design. `StylePicker.svelte`
    ist einzeln nutzbar.
- **Verworfen:**
  - *UI-Bibliothek oder Tailwind vorgeben:* bindet an einen Stack, Devwerft baut aber beliebige
    Software. Beide lassen sich auf die Variablen abbilden.
  - *Style Dictionary oder ein Farb-Paket:* bräuchte Node im Projekt oder eine große Abhängigkeit
    für rund 100 Zeilen fester Umrechnung.
  - *Webfonts laden:* fragt fremde Server an. Es gibt nur Systemschriften, eigene Schriften gehen
    über `overrides`.
- **Folgen:** `design.json` kann aus fremden Repositories stammen, deshalb prüft der Kern jeden
  Wert, bevor er in CSS landet, und folgt keinem verlinkten `design`-Ordner. Spielprojekte bleiben
  beim Design des Spielstudios (ADR-0011). Liegt ein Projekt in einem Unterordner eines größeren
  Repositorys, kennt der Feature-Ablauf nur ein Design an der Wurzel.
