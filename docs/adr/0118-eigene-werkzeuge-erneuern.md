# ADR-0118: DEVwerft erneuert, was es selbst installiert hat

- **Status:** angenommen (2026-12-31), ergänzt ADR-0104 und ADR-0059
- **Kontext:** DEVwerft installiert auf leeren Rechnern Git, Node.js und den Agenten in einen eigenen Ordner
  (ADR-0104). Danach blieb dort alles, wie es war: Jedes Node.js ab Version 18 galt als fertig, ein vorhandener
  Agent wurde übersprungen, und auch eine neue App tauschte nichts aus. Agenten erneuern sich in der App nicht
  selbst, ihr Ordner ist für sie nur lesbar und `DISABLE_AUTOUPDATER` ist gesetzt. Dabei schloss Node.js am
  9.12.2026 vier schwere Lücken
  ([26.15.0](https://nodejs.org/en/blog/vulnerability/december-2026-security-releases)) und am 17.12. eine
  kritische ([26.15.1](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)). Die
  erste ausgelieferte Fassung ist schon 26.15.1, die nächste Lücke bliebe aber für immer offen.
- **Optionen:** nur einen Hinweis zeigen (den versteht die Zielgruppe nicht) · die neueste Fassung beim Hersteller
  erfragen (ungeprüft und ohne Prüfsumme aus dem Quellcode) · beim nächsten Start der App austauschen, bevor
  etwas läuft (mit Autopilot im Infobereich läuft sie wochenlang) · im Hintergrund daneben laden und tauschen,
  sobald nichts läuft
- **Entscheidung:**
  - **Nur Eigenes.** Angefasst wird allein der Werkzeugordner: Git, Node.js und dort die Agenten, die DEVwerft
    installiert (`toolbox::renew`). Programme des Nutzers bleiben, auch wenn sie alt sind.
  - **Neue Fassungen kommen mit der App.** Git und Node.js mit Prüfsumme aus `toolbox::packages`, Agenten in der
    neuesten geprüften Fassung aus `checked-versions.json`. Was neuer ist, wird nie zurückgestuft.
  - **Erst ausprobieren, dann tauschen.** Das Neue liegt daneben und muss dort seine Version nennen, Node.js auch
    die von npm. Dann tauscht `toolbox::swap` durch Umbenennen und probiert es am endgültigen Platz noch einmal.
    Läuft es nicht, kommt das Alte zurück. Stürzt die App dazwischen ab, holt es `toolbox::activate` beim nächsten
    Start zurück, bevor etwas anderes beginnt.
  - **Nur, wenn nichts läuft.** `process::in_use` zählt jedes Programm, das die App startet, auch offene
    Terminals. `process::alone` gelingt erst, wenn keines mehr läuft, und hält neue Starts an, solange getauscht
    wird. Zusätzlich darf kein Agent angemeldet sein. Sonst versucht es die App nach fünf Sekunden
    wieder und dann immer seltener, höchstens alle fünf Minuten. Das Geladene bleibt.
  - **Eine kaputte Fassung kommt nicht wieder.** Der Ordner `abgelehnt` merkt sie sich, bis eine neuere App eine
    andere mitbringt oder jemand auf „Noch einmal versuchen“ klickt.
  - **Ohne Frage, aber sichtbar.** Es beginnt eine Minute nach dem Start von selbst. „Einrichtung“ zeigt, was
    DEVwerft installiert hat, wie aktuell es ist und worauf es wartet.
- **Grenzen:** Eine Lücke schließt sich erst mit der nächsten Version der App. Ausprobiert wird nur der Start, nicht
  ein ganzer Auftrag; dafür prüft der Verträglichkeitswächter die Agenten täglich. Für eine neu gebaute Ausgabe
  derselben Git-Fassung (`dugite-native` unter Linux und macOS) nennt `--version` keinen Unterschied, sie wird
  nicht erkannt. Ein Programm aus unserem Ordner, das außerhalb der App läuft, sieht DEVwerft nicht: Unter Windows
  sperrt es seinen Ordner und der Austausch wartet, unter Linux und macOS läuft es mit den alten Dateien weiter,
  soweit sie geladen sind.
- **Folgen:** Programme startet neuer Code über `sandbox::spawn` oder `sandbox::finish`, sonst mit `held_output`
  statt `output`. Wer lange läuft und keines unserer Werkzeuge nutzt, meldet sich mit `Tree::release` ab.
  `cargo test -p devwerft-core --test toolbox -- echt` erneuert wirkliche Agenten und läuft täglich in der CI.
