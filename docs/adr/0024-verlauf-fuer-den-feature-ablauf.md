# ADR-0024: Verlauf für den geführten Feature-Ablauf

- **Status:** angenommen (2026-12-19)

## Kontext

Freie Sitzungen haben seit ADR-0018 einen Verlauf. Der geführte Feature-Ablauf
(ADR-0012) hatte keinen: Wer während eines Ablaufs die Ansicht wechselte, sah
ihn danach nicht mehr, obwohl er im Hintergrund weiterlief. Nach einem Neustart
war nicht mehr erkennbar, welche Features gebaut wurden und wie sie endeten.

## Entscheidung

- Jeder Ablauf bekommt von der Oberfläche eine Verlaufs-ID. Das Backend bucht
  alle Meldungen (`FlowEvent`) in einen `FlowRecord` und speichert ihn unter
  `<App-Daten>/flows/<id>.json`, getrennt von den Sitzungen, weil ein Ablauf
  Phasen, Prüfungen und ein Ergebnis mit Branch, Commit und Pull Request hat.
- Gespeichert wird bei jeder wichtigen Meldung (Phase, Prüfung, Plan, Ergebnis).
  Arbeitsschritte des Agenten kommen oft und landen mit der nächsten wichtigen
  Meldung auf der Platte. Mehr als 800 Meldungen je Ablauf werden nicht
  aufgehoben; zuerst fallen alte Arbeitsschritte weg.
- Das Ergebnis geht erst an die Oberfläche, wenn Modell, Kosten und Tokens des
  Laufs feststehen, damit der Verlauf beim Abschluss vollständig ist.
- `flow_attach` tauscht den Kanal unter derselben Sperre, unter der gebucht
  wird. Die Ansicht hängt sich beim Öffnen automatisch an einen laufenden
  Ablauf des Projekts an.
- Als laufend gespeicherte Abläufe, die nach einem Neustart nicht mehr laufen,
  gelten als „Unterbrochen“. Sie lassen sich mit denselben Angaben erneut
  starten.
- Die Oberfläche baut die Ansicht aus den gespeicherten Meldungen neu auf
  (`replay`), dieselbe Logik wie im Live-Betrieb.

## Folgen

- Abläufe überstehen Ansichtswechsel und Neustarts; die Liste „Letzte Abläufe“
  zeigt Status, Agent, Modell, Verbrauch und Branch oder Pull Request.
- Wie bei ADR-0018 bleibt alles lokal. Der Verlauf enthält Ziel, Plan und
  Zusammenfassungen, aber keine Zugangsdaten.
- Grundlage für D6 (Issue → Pull Request): ein Ablauf lässt sich später einem
  Issue zuordnen.
