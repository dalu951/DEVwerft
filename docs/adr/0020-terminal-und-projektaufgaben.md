# ADR-0020: Eingebautes Terminal, Projektaufgaben und Dev-Server-Vorschau

- **Status:** angenommen (2026-12-19)
- **Kontext:** Wer in DEVwerft an einem Projekt arbeitet, soll für Shell-Befehle, Tests und den
  Dev-Server nicht in ein anderes Programm wechseln müssen. Die üblichen Aufgaben eines Projekts
  sollen ohne Einrichtung auffindbar sein, und ein laufender Dev-Server soll sich direkt ansehen
  lassen.
- **Entscheidung:**
  - Terminals laufen in einem **Pseudo-Terminal über `portable-pty`** (aus WezTerm, Linux,
    macOS, Windows) im Rust-Kern (`devwerft_core::terminal`). Die Oberfläche zeigt sie mit
    **xterm.js** (`@xterm/xterm`, `@xterm/addon-fit`). Eingabe, Größe und Farben verhalten sich
    wie in einem normalen Terminal.
  - **Aufgaben** werden ohne Konfiguration erkannt: Skripte aus `package.json` (mit dem
    Paketmanager aus der Lock-Datei: npm, pnpm, yarn, bun), feste Cargo-Befehle (`build`,
    `test`, `run` bei Programmen, `clippy`, `fmt`) und Ziele aus dem Makefile (ohne Variablen
    und Musterregeln). Eine Aufgabe startet ihr Programm direkt im PTY, nicht über eine Shell.
    Das Backend startet nur Aufgaben, die es selbst im Projekt gefunden hat (Start per ID).
  - **Dev-Server:** Die Ausgabe jedes Terminals wird nach der ersten lokalen Adresse
    durchsucht (`http://localhost:5173/`, `0.0.0.0:3000`, „listening on port 8080“), ohne
    Farbcodes. Ist eine gefunden, erscheint die Vorschau als `iframe` unter dem Terminal. Die
    CSP erlaubt dafür nur `frame-src http://localhost:* http://127.0.0.1:*`. „Im Browser öffnen“
    geht über `tauri-plugin-opener` im Backend und nur für Adressen auf dem eigenen Rechner;
    die Oberfläche bekommt keine Opener-Berechtigung.
  - Terminals gehören zum Projekt und **laufen weiter**, wenn man Ansicht oder Projekt wechselt.
    Das Backend hebt je Terminal die letzten 256 KB Ausgabe auf; beim Zurückkehren hängt sich
    die Ansicht mit `terminal_attach` wieder an.
  - **Anhalten** beendet die ganze Prozessgruppe (unter Unix `SIGTERM`, nach 2 s `SIGKILL`),
    damit z. B. `npm run dev` auch den gestarteten `vite` mitnimmt. Schließen eines Terminals
    hält es ebenfalls an.
  - **Nach einem Neustart** (Nachtrag 23.12.): Welche Terminals je Projekt offen waren (Titel,
    Aufgaben-ID, Befehl), steht in `<App-Daten>/terminals.json`, nie die Ausgabe, weil sie
    Geheimnisse enthalten kann. Beim nächsten Öffnen des Bereichs bietet DEVwerft sie an
    („Beim letzten Mal offen“); nichts startet von selbst, man öffnet einzeln oder alle oder
    verwirft die Liste.
- **Folgen:** Keine Aufgaben-Konfiguration nötig; `just` und `task` kamen mit #80 dazu. Laufende
  Prozesse überleben keinen Neustart der App, nur die Liste, was offen war. Die Vorschau zeigt nur, was der Dev-Server in einem `iframe` erlaubt
  (Seiten mit `X-Frame-Options: DENY` öffnet man im Browser).
