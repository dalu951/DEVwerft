# ADR-0070: Nachsteuern, während der Agent arbeitet

- **Status:** angenommen (2026-12-23), ergänzt ADR-0018, ADR-0026 und ADR-0049
- **Kontext:** Während ein Agent arbeitete, war das Eingabefeld gesperrt. Wer etwas ergänzen oder
  korrigieren wollte, musste warten oder den Lauf abbrechen. Alle Agenten können eine Unterhaltung
  fortsetzen, aber nur manche hören mitten in der Arbeit zu.
- **Entscheidung:**
  - **Warteschlange für alle Agenten:** Nachrichten reihen sich hinter dem laufenden Auftrag ein. Endet
    er erfolgreich, startet die App den nächsten in derselben Unterhaltung. Bis dahin lassen sie sich
    umordnen und zurückziehen. Zuständig ist das Backend, damit es auch weitergeht, wenn die Ansicht
    gewechselt wird.
  - **Genau einmal:** Die Warteschlange steht im Verlauf der Sitzung (`SessionRecord::queue`) und wird
    bei jeder Änderung gespeichert. Eine Nachricht verlässt sie im selben Schreibvorgang, in dem sie als
    Auftrag im Verlauf erscheint. Startet der Agent dann doch nicht, kommt sie an ihren Platz zurück.
  - **Nach Fehler oder „Anhalten“ entscheidet der Mensch:** Dann wartet der Rest, bis er „Jetzt senden“
    wählt. Eine Nachricht, die auf einem gescheiterten Auftrag aufbaut, ist oft überholt.
  - **„Sofort sagen“ nur mit Bestätigung:** Freie Sitzungen mit Claude Code laufen immer mit
    `--input-format stream-json` und `--replay-user-messages`. Der Agent liest eine Zeile auf stdin nach
    dem nächsten Arbeitsschritt und wiederholt sie dann mit ihrer `uuid`. Erst damit gilt die Nachricht
    als zugestellt und verlässt die Warteschlange. Endet der Lauf vorher, wartet sie wieder.
  - **Späte Zwischenrufe:** Kommt die Nachricht an, wenn die letzte Antwort schon entsteht, meldet
    Claude Code ein Ergebnis und fängt dafür noch einmal an. Die App hält das erste Ergebnis zurück und
    meldet am Ende eines, mit dem Verbrauch beider Durchgänge. Fängt der Agent binnen 30 Sekunden nicht
    neu an, gilt das erste.
  - **Budget:** Jede eingereihte Nachricht ist ein eigener Start und fragt den Zähler streng. Ein
    Zwischenruf gehört zum laufenden Auftrag, der auch sonst nicht abgebrochen wird.
- **Geprüft** mit Claude Code 2.1.357 und einem nachgebauten Modell: ein und mehrere Zwischenrufe
  mitten in der Arbeit, während der letzten Antwort und als `/`-Befehl. Der Verträglichkeitswächter
  (ADR-0059) prüft die Bestätigung mit jeder neuen Version.
- **Alternativen:**
  - *Warteschlange in der Oberfläche:* einfacher, aber sie ginge mit einem Neustart verloren und
    stünde still, sobald die Ansicht gewechselt wird.
  - *Den Lauf abbrechen und mit der Nachricht fortsetzen:* ginge bei jedem Agenten, verwirft aber
    angefangene Arbeit und kann Befehle mittendrin beenden.
  - *Ohne Bestätigung als zugestellt zählen:* Dann ginge Gesagtes verloren, wenn der Agent abstürzt.
- **Folgen und Grenzen:**
  - Stürzt die App selbst ab, nachdem der Agent einen Zwischenruf gelesen hat, aber bevor sie das
    gespeichert hat, wartet er noch einmal. Doppelt ist hier besser als verloren.
  - „Sofort sagen“ geht nur ohne Anhang, denn der Ordner mit Anhängen muss beim Start freigegeben sein.
  - Der Agent liest erst nach dem laufenden Arbeitsschritt. Ein langer Test verzögert das.
  - Codex, OpenCode und die anderen hören erst mit einer dauerhaften Verbindung zu. Sie folgt eigenen
    Paketen; `HarnessKind::steerable` ist dafür der Schalter.
  - Nicht dabei: Feature-Ablauf, parallele Agenten, „Mein Produkt“ und das Handy.
