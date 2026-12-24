# ADR-0077: Eigene Automationen in Klartext

- **Status:** angenommen (2026-12-23), ergänzt ADR-0010, ADR-0046, ADR-0049, ADR-0051, ADR-0062 und ADR-0076
- **Kontext:** Autopilot und Wächter erledigen feste Aufgaben. Wer jeden Morgen einen Bericht oder
  einen ersten Blick auf neue Issues will, musste daran denken und selbst eine Sitzung öffnen. Einen
  Server, der Ereignisse annimmt, betreibt das Projekt nicht und will es auch nicht.
- **Entscheidung:**
  - **Auftrag in eigenen Worten plus Auslöser:** Zeitplan (Wochentage, Uhrzeit), neues Issue, neuer
    Kommentar oder fertiger CI-Lauf. Dazu gehören Agent, Freiheitsstufe und Grenzen. Neue
    Automationen sind aus, damit zuerst ein Probelauf möglich ist.
  - **Erst vergeben, dann starten.** `AutomationStore` schreibt Termin oder Ereignis zusammen mit
    dem Lauf in einem Zug fest, bevor der Agent beginnt. Bricht die App danach ab, gilt der Lauf als
    unterbrochen und beginnt nicht von selbst neu. Lieber ein Lauf zu wenig als einer doppelt.
  - **Höchstens ein Nachholen:** Fällig ist immer nur der jüngste Termin. Eine Woche Ruhezustand
    ergibt einen Lauf, nicht sieben. Termine gelten in Ortszeit, Zeitumstellung und Reisen lösen
    keinen Termin zweimal aus.
  - **Ereignisse durch Abfragen,** alle fünf Minuten. Der erste Blick merkt sich nur den Stand,
    Vorhandenes löst nichts aus. Alles Neue eines Blicks wird ein einziger Lauf.
  - **Fremde Texte sind Daten.** Sie laufen durch `foreign` (ADR-0046) und stehen nie im Auftrag des
    Nutzers. Bei Ereignissen ist „Selbstständig“ nicht wählbar: Wer ein Issue schreibt, soll auf dem
    Rechner keine Befehle auslösen können. Aus demselben Grund startet DEVwerft nach solchen Läufen
    auch keine Tests und Builds. Die Suche nach Zugangsdaten und die Paketprüfung laufen trotzdem.
  - **Änderungen nur in einer eigenen Arbeitskopie,** nie im Projektordner, nie übertragen, nie
    zusammengeführt. Nach Zeitplan laufen danach die Prüfungen, höchstens mit einem Schritt zum Nachbessern.
    Ohne Änderung verschwindet die Kopie wieder.
  - **Ausstattung der Arbeitskopie (ADR-0076):** Nach Zeitplan bekommt sie, was für parallele Agenten
    eingestellt ist: Einrichtung, mitgenommene Dateien, eigenen Port. Scheitert die Einrichtung, endet
    der Lauf, bevor der Agent Geld kostet. Nach Ereignissen gibt es nur den Port: keine
    Geheimdateien in der Kopie und keine Skripte des Projekts, die ein fremder Text anstößt. Das
    verkleinert die Angriffsfläche, ist aber keine Lesesperre für den Projektordner.
  - **Grenzen:** Läufe am Tag, Dollar und Tokens im Monat je Automation, zusätzlich zum Budget aus
    ADR-0049. Hält eine Grenze, die Vertrauensprüfung oder die Pause des Autopiloten den Start auf,
    bleibt der Termin oder das Ereignis offen, statt verloren zu gehen.
  - **Ergebnisse** gehen in den Posteingang (ADR-0062). Bei Zeitplänen ersetzt das neue das alte.
- **Verworfen:** Webhooks (bräuchten einen Server), Cron-Ausdrücke (versteht kaum jemand),
  automatische Wiederholung nach Fehlern (kostet Geld, ohne dass jemand zusieht).
- **Folgen und Grenzen:**
  - Läuft nur, solange Rechner und DEVwerft laufen. Höchstens zwei Läufe zugleich, je zwei Stunden.
  - Das Budget wird vor dem Start geprüft. Ein laufender Schritt darf es überschreiten.
  - Codex und Gemini melden nur Tokens. Kimi kann nicht nur lesen und steht deshalb nicht zur Wahl.
  - Kommentare gibt es bei GitHub, Gitea, Forgejo und GitLab, Issues zusätzlich bei Azure DevOps.
    Bitbucket kann nur CI. Ein wiederholter CI-Lauf mit gleichem Ergebnis zum selben Commit zählt
    nicht als neu.
  - Aus einer Sicherung kommen Automationen ausgeschaltet zurück, damit nicht zwei Rechner dieselbe
    ausführen.
  - Geprüft ist eine Woche mit gestellter Uhr (`tests/automation.rs`), dazu Zeitplan, Issue, Absturz
    und versäumter Termin in der App mit nachgestelltem Agenten und Git-Dienst. Eine echte Woche
    Betrieb mit echten Agenten steht aus.
- **Nachtrag (2026-12-24):** Kimi kann ab Version 2.11 nur lesen (ADR-0082) und steht damit zur Wahl. Mit dem Abo
  startet es trotzdem nicht ohne Aufsicht (ADR-0081).
