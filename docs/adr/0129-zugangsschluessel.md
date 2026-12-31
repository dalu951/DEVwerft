# ADR-0129: Zugangsschlüssel nennt der Agent, bekommt aber nur das laufende Produkt

- **Status:** angenommen (2026-12-31), ergänzt ADR-0039, ADR-0063 und ADR-0064
- **Kontext:** Ein Produkt, das Karten oder Übersetzungen abruft, braucht oft einen Zugangsschlüssel. „Mein Produkt“
  kannte dafür keinen Weg. Es hielt nur an, wenn schon einer in einer Datei stand. Wer nicht programmiert, schreibt ihn
  dann in einen Wunsch, und er landet im Auftrag, im Verlauf und am Ende im Code.
- **Optionen:** `.env` im Projekt (lesbar für den Agenten, leicht mitgesichert) · Schlüssel im Auftrag (geht an den
  Anbieter des Modells) · Schlüsselbund und Umgebungsvariable nur für das laufende Produkt
- **Entscheidung:**
  - **Der Agent nennt, was gebraucht wird,** in `.devwerft/keys.json`: Name, Dienst, Zweck, Adresse, Schritte, Kosten.
    Nie einen Wert. Die Datei gehört zum Projekt. Namen müssen auf `_KEY`, `_TOKEN` und Ähnliches enden, damit niemand
    `PATH` oder `NODE_OPTIONS` setzt. Ist die Datei unbrauchbar, bessert der Agent in der Endkontrolle nach.
  - **Der Wert liegt im Schlüsselbund** (`journey::KeyStore`). In `produktschluessel.json` stehen nur Namen, damit nicht
    jede Ansicht den Schlüsselbund entsperren muss.
  - **Nur das laufende Produkt bekommt ihn,** als Umgebungsvariable: beim Öffnen, im Probelauf, in der Vorschau
    und beim Ausprobieren am Handy (ADR-0133). Agenten, Tests, Builds, Shells und parallele Arbeitskopien bekommen
    ihn nicht.
  - **Gefragt wird einmal, nach dem Bau** und vor dem Probelauf. Man kann ohne Schlüssel weitermachen. Das Produkt
    startet trotzdem und sagt, was fehlt.
  - **Der Probelauf passt auf.** Taucht ein Schlüssel in einer Anfrage der Seite oder einer Antwort des eigenen Servers
    auf, wird das Produkt nicht fertig, bis es behoben ist. Bilder davon verschwinden, und aus allen Texten für den
    Agenten wird der Wert entfernt. Auch in versionierten Dateien wird nach ihm gesucht.
  - **Texte an den Agenten,** in denen ein eingetragener Schlüssel steht, nimmt die App nicht an.
  - **Reine Browser-Produkte** bekommen eine Warnung und den Vorschlag, einen Dienst ohne Schlüssel zu nehmen.
  - **Das Paket für den eigenen Server** enthält nur die Namen und eine Anleitung, die Werte trägt man dort ein.
- **Grenzen:** Das laufende Produkt ist Code vom Agenten. Es kennt den Schlüssel und könnte ihn verschicken oder in eine
  Datei schreiben, der Probelauf sieht nur, was im Browser ankommt. Werte unter acht Zeichen und Kennungen (`_ID`,
  `_SID`) werden nicht gesucht, veränderte (etwa als Base64) nicht erkannt. Ein Schlüssel, der noch nicht eingetragen
  ist, fällt in einem Wunsch nicht auf, einer in einem Anhang auch nicht. Wo die Abschottung schwach ist, könnte ein
  gleichzeitig laufender Agent die Umgebung des Produkts lesen. Ob ein Schlüssel stimmt, prüft DEVwerft nicht. Zieht der
  Projektordner um, trägt man die Schlüssel neu ein. Nicht mit einem echten Modell oder Dienst geprüft.
- **Folgen:** Wer das Produkt an einer neuen Stelle startet, holt die Umgebung über `commands::keys::env`. Wer Texte des
  Nutzers an den Agenten eines Produkts gibt, fragt vorher `commands::keys::refuse`.
