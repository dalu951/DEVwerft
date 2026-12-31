# ADR-0143: Rechte in Gruppen und gesperrte Konten

- **Status:** angenommen (2026-12-31), ergänzt ADR-0108
- **Kontext:** In einer Gruppe durfte jedes Mitglied alles eintragen, ändern und löschen. Eine Trainerin, deren
  Termine die Eltern nur lesen sollen, ging damit nicht. Der Betreiber konnte ein Konto nicht sperren, und wer
  sein Konto löschte, ließ alles zurück, was er in Gruppen eingetragen hatte.
- **Entscheidung:**
  - **Drei Rollen je Gruppe:** `owner` verwaltet, `member` trägt ein, `reader` liest nur. Die ersten beiden gab es
    schon, vorhandene Mitglieder behalten ihre Rechte. Die Rolle steht beim Einladungslink und lässt sich danach
    ändern. Verwalten geht nie per Link. Ein weiterer Link ändert die Rolle eines Mitglieds nicht.
  - **Geprüft wird in der Abfrage:** Jedes Schreiben nennt die erlaubten Rollen (`WRITABLE` in `entries.js`). Wer den
    Eintrag sieht, aber nicht ändern darf, bekommt 403, alle anderen weiterhin 404.
  - **Mindestens eine Person verwaltet:** Die letzte kann ihr Recht nicht abgeben. Geht sie oder wird sie gesperrt,
    übernimmt, wer am längsten dabei ist, zuerst jemand, der schon eintragen darf. Gesperrte zählen nicht.
  - **Sperren (`users.blocked`)** kann nur der Betreiber, sich selbst nicht. Die Sperre löscht alle Anmeldungen und
    Links für ein neues Passwort, und jede Anfrage prüft sie noch einmal, auch eine, die schon unterwegs war.
    Einladungen in die Gruppen des Kontos gelten nicht mehr. Einträge und Mitgliedschaften bleiben, damit das
    Freigeben alles wiederherstellt. Dass ein Konto gesperrt ist, erfährt beim Anmelden nur, wer das Passwort kennt.
    E-Mails (ADR-0140) bekommt es keine, geprüft unmittelbar vor der Übergabe an den Mailserver. Nach dem Freigeben
    geht hinaus, was höchstens 24 Stunden alt ist.
  - **Löschen mit Einträgen:** `created_by` hält fest, wer etwas eingetragen hat. Beim Löschen des Kontos bleibt
    Geteiltes wie bisher in der Gruppe, auf Wunsch geht es mit. Das gilt für jede Tabelle mit dieser Spalte.
  - **Der Fremdenblick probiert jede Rolle:** Kennt eine Gruppe `owner` und `reader`, bekommt das Mitglied unter den
    Testkonten nacheinander jede Rolle unterhalb der Verwaltung und versucht jede Adresse, die etwas ändert, auch
    die, sich selbst zu befördern. Ein Fund ist, wenn `reader` irgendetwas an der Gruppe ändert oder ergänzt oder
    eine andere Rolle Mitglieder, Gruppe oder Einladungen.
- **Bestehende Produkte** haben eine eigene Kopie des Bausteins und bleiben, wie sie sind. Ohne die Rolle `reader`
  prüft der Fremdenblick sie wie bisher, ein Test hält das am alten Stand fest.
- **Verworfen:**
  - *Rechte je Eintrag:* schwer zu erklären, und jede Abfrage bräuchte eine zweite Bedingung.
  - *Frei benannte Rollen:* Die Probe wüsste nicht, was sie dürfen.
  - *Gesperrte Konten aus ihren Gruppen nehmen:* Das Freigeben könnte sie nicht wiederherstellen.
- **Grenzen:** Wer gesperrt ist und von jemandem eine neue Einladung bekommt, kann mit einer anderen E-Mail-Adresse
  ein neues Konto anlegen. Mit `OPEN_SIGN_UP=yes` geht das auch ohne. Bei Einträgen von vor dieser Umstellung ist
  unbekannt, von wem sie sind, sie bleiben beim Löschen des Kontos in der Gruppe. Sind in einer Gruppe nur noch
  Lesende übrig, übernimmt eine davon die Verwaltung und darf dann auch eintragen.
