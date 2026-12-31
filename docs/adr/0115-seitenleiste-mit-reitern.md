# ADR-0115: Die Seitenleiste fasst Bereiche in Einträgen mit Reitern zusammen

- **Status:** angenommen (2026-12-31), ergänzt ADR-0016 und ADR-0039
- **Kontext:** Jede neue Funktion brachte ihren eigenen Eintrag mit. Die volle Ansicht hatte zuletzt 25 davon
  und passte nicht mehr auf den Schirm. Wer aus der einfachen Ansicht kam, stand vor einer langen Liste ohne
  Ordnung.
- **Optionen:** Einträge nur unter Überschriften gruppieren (bleibt genauso lang) · Gruppen in der Leiste
  aufklappen (offen wieder lang, und die Einträge darunter springen) · Bereiche zu neuen Ansichten verschmelzen
  (großer Umbau, alte Sprungziele und Texte gingen verloren) · wenige Einträge, deren Bereiche Reiter sind
- **Entscheidung:**
  - **Bereich und Eintrag sind zweierlei** (`src/lib/sections.ts`). Bereiche (`Area`) bleiben die Sprungziele für
    Texte, Befehlspalette, Adresse und Posteingang. Einträge (`Entry`) ordnen sie nur in der Leiste.
  - **Höchstens 14 Einträge.** Mehrere Bereiche haben „Sitzungen“, „Planen“, „Code“, „Pflege“, „Agenten“ und
    „Verbindungen“. „Neues Projekt“ steht nur noch in der Projektauswahl.
  - **Ein Klick mehr, nicht zwei:** Ein Eintrag öffnet den zuletzt gezeigten Reiter, sonst den ersten, der sich
    gerade öffnen lässt. Gemerkt wird das bis zum Ende der App.
  - **Die einfache Ansicht bleibt, wie sie war.** Ihre Bereiche stehen alle für sich, ohne Reiter. Führt ein Text
    in einen ausgeblendeten Bereich, erscheint sein Eintrag, solange er offen ist.
  - **Reiter sind Navigation** (`AreaTabs.svelte`, `role="navigation"`, `aria-current`) und keine `tablist`. Viele
    Bereiche haben innen schon eigene Reiter.
  - **Namen führen überall hin:** Nennt ein Text einen Bereich, der nur noch ein Reiter ist, zeigt ihn auch die
    volle Ansicht mit `Pointed`. Dasselbe gilt für alle Fehlermeldungen.
- **Grenzen:** Wer einen Bereich in der Leiste sucht, muss einmal lernen, wo er jetzt steht. Dabei helfen die
  Befehlspalette, die den Eintrag daneben nennt, und die Übersicht im Handbuch.
- **Folgen:** Ein neuer Bereich kommt als Reiter in einen vorhandenen Eintrag. `sections.test.ts` scheitert bei
  mehr als 14 Einträgen, bei einem Bereich ohne Eintrag und bei Namen, die nirgends hinführen.
