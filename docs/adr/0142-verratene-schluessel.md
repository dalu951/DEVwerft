# ADR-0142: Verratene Schlüssel bleiben offen, bis der alte gesperrt ist

- **Status:** angenommen (2026-12-31), ergänzt ADR-0027, ADR-0042 und ADR-0129
- **Kontext:** DEVwerft meldete Schlüssel nur, solange sie in den heutigen Dateien standen. Nahm der Agent einen heraus,
  galt alles als sauber, obwohl er in alten Commits lesbar blieb. Eine Anleitung gab es nicht. Auch der Spiegel
  übertrug solche Commits. Die Vorschau zeigte die ersten vier Zeichen, die beim Anbieter meist gar nicht helfen.
- **Optionen:** Verlauf umschreiben (hilft nicht, wenn jemand den Code schon hat, und verändert alle Commits) ·
  `gitleaks` mitliefern (weiteres Programm je Plattform, andere Regeln als beim Commit) · den Schlüssel beim Anbieter
  probieren (schickt ihn über das Netz) · eigene Regeln auf alte Commits anwenden und den Menschen bestätigen lassen
- **Entscheidung:**
  - **Ein Fund ist ein Schlüssel, keine Fundstelle.** `care::leaks` erkennt ihn an einer Prüfsumme wieder, egal in
    wie vielen Dateien und Commits er steht. Angezeigt und gespeichert werden höchstens seine letzten vier Zeichen, bei
    weniger als 16 Zeichen und bei privaten Schlüsseln keines.
  - **Durchsucht wird alles Erreichbare:** Branches, Tags und zuletzt geholte Stände der Dienste. Danach nur noch, was
    neu ist. Ändern sich die Regeln, beginnt die Suche von vorn (`RULES_VERSION`).
  - **Erledigt ist ein Fund erst, wenn der Mensch bestätigt,** dass der alte Schlüssel gesperrt ist, oder sagt, dass es
    nie ein echter war. Weder das Entfernen aus dem Code noch ein umgeschriebener Verlauf noch ein nachträgliches
    `devwerft:ignore` räumt ihn weg, sonst könnte ein Agent ihn mit einem Kommentar erledigen. Beides lässt sich
    zurücknehmen. Stand ein Schlüssel nie in einem Commit und ist wieder weg, verschwindet der Fund.
  - **Drei Schritte:** neuen holen, sicher eintragen, alten sperren. Für elf Anbieter mit eigener Seite und Anleitung,
    sonst allgemein. In „Mein Produkt“ führt der zweite Schritt zu den Zugangsschlüsseln (ADR-0129).
  - **Der Spiegel** durchsucht alle Commits, die zum ersten Mal ins Ziel kämen, beim ersten Mal also den ganzen Verlauf.
    Abgehakte Funde lässt er durch. Was schon im Ziel liegt, hält er nicht mehr auf.
  - **Sicherheitswache und Autopilot** zählen offene Funde, auch in alten Commits.
- **Grenzen:** Ob der alte Schlüssel gesperrt ist, prüft DEVwerft nicht. Gefunden wird nur, was die Regeln kennen; Zeilen
  über 2000 Zeichen, Dateien über 1 MB und Binärdateien bleiben außen vor. In einem flachen Klon fehlt der ältere Verlauf,
  das steht dann dabei. Beispiele in alten Tests können Fehlalarme auslösen. Ein normaler Push über „Git“ wird nicht
  aufgehalten. Die Ablage zieht mit den App-Daten nicht um, auf einem neuen Rechner fragt DEVwerft noch einmal. Seiten und
  Schritte der Anbieter wurden am 31.12.2026 in deren Anleitungen nachgelesen, nicht mit echten Konten durchgespielt.
- **Folgen:** Eine neue Regel in `care/security.rs` erhöht `RULES_VERSION`. Gehört sie zu einem Anbieter, bekommt sie einen
  Eintrag in `care/leaks/provider.rs` und zwei Texte in `messages/leaks.ts`. Der Stand liegt in
  `verratene-schluessel.json` im Konfigordner.
