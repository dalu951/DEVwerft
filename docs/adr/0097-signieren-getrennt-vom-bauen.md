# ADR-0097: Updates signieren, getrennt vom Bauen

- **Status:** angenommen (2026-12-24), ändert den Ablauf aus ADR-0020 und ergänzt ADR-0092
- **Kontext:** Installierte Apps nehmen jedes Update an, das mit dem Schlüssel des Projekts unterschrieben ist.
  Der Schlüssel lässt sich nicht einfach tauschen. Bisher stand er in der Umgebung des Schritts, der
  baut. Dort laufen Vite und die Bauskripte hunderter fremder Pakete, und jedes hätte ihn lesen können.
  Derselbe Schritt hatte auch das Recht, Dateien im Release zu ersetzen.
- **Optionen:** Schlüssel im Bauschritt lassen · im selben Job nach dem Bauen signieren (ein fremdes
  Skript könnte dort noch laufen oder Programme verändert haben) · `minisign` aus Ubuntu nehmen (müsste
  Tauris Angaben zur Version nachbilden) · eigener Job mit `tauri signer sign`
- **Entscheidung:** Drei Aufgaben, drei Jobs in `release.yml`:
  - **`build`** baut und packt, ohne Schlüssel und nur mit Leserecht. Tauri packt Updates nur, wenn es
    sie auch unterschreibt. Deshalb erzeugt der Schritt einen Wegwerfschlüssel. So bleiben die Pakete
    dieselben wie bisher, besonders das Archiv für macOS. Die Signaturen daraus werden nicht aufgehoben.
  - **`sign`** hat als einziger den echten Schlüssel, auf einem frischen Rechner ohne Zwischenspeicher und
    ohne Schreibrecht. `npm ci --ignore-scripts` packt nur aus, was die Sperrdatei mit Prüfsumme nennt.
    Ausgeführt wird davon allein das Signaturprogramm von Tauri, mit `--app-version`, weil die App die
    Version in der Signatur verlangt.
  - **`proof`** legt alles zum Release. Er baut nichts und sieht den Schlüssel nicht.
  - **Gegenprobe:** `scripts/release-updates.mjs` prüft jede Signatur wie die App, gegen den öffentlichen
    Schlüssel, der in ihr steckt, und bricht sonst ab. Das läuft auch im Probelauf.
  - **`latest.json`** schreibt dasselbe Skript statt `tauri-action`, mit denselben Namen je System. Die Adressen
    zeigen auf die Release-Seite statt auf die Schnittstelle von GitHub, die Anfragen begrenzt. Die Liste
    steht jetzt auch in den Prüfsummen.
- **Grenzen:**
  - Geschützt ist der Schlüssel, nicht der Inhalt. Verändert ein fremdes Paket beim Bauen die App, wird auch
    das unterschrieben. Dagegen helfen Sperrdateien, Wartefrist (ADR-0052) und Prüfung der Pakete.
  - Das Signaturprogramm kommt selbst aus npm. Es ist auf eine Prüfsumme festgelegt.
  - Zertifikate von Apple und Microsoft bleiben beim Bauen, weil Tauri die App vor dem Packen damit
    unterschreibt. Zurzeit sind keine gesetzt. Vor dem ersten Zertifikat lohnt ein neuer Blick darauf.
- **Folgen:** Ein Release braucht einen Job mehr, der wenige Minuten dauert. `tauri-action` entfällt. Neue
  Paketarten müssen zusätzlich in `scripts/release-updates.mjs` stehen, sonst bricht der Lauf ab.
