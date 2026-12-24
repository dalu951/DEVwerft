// Zustimmung, bevor etwas vom Handy bei einem KI-Anbieter landet (ADR-0094).
// Gefragt wird einmal, vor der ersten Nachricht. Lesen geht ohne.

const KEY = "devwerft.companion.ai-consent";

class Consent {
  given = $state(false);
  /** Die Frage ist gerade offen. */
  asking = $state(false);
  /** In der Vorführung gilt die Antwort nur bis zu ihrem Ende. */
  #demo = false;
  #open: ((yes: boolean) => void)[] = [];

  constructor() {
    this.#read();
  }

  /** `true`, sobald gesendet werden darf. Mehrere Fragende bekommen eine Antwort. */
  ask(): Promise<boolean> {
    if (this.given) return Promise.resolve(true);
    this.asking = true;
    return new Promise((done) => this.#open.push(done));
  }

  answer(yes: boolean) {
    this.asking = false;
    if (yes) this.#keep(true);
    for (const done of this.#open.splice(0)) done(yes);
  }

  revoke() {
    this.#keep(false);
  }

  rehearse(on: boolean) {
    if (this.asking) this.answer(false);
    this.#demo = on;
    if (on) this.given = false;
    else this.#read();
  }

  #read() {
    this.given = globalThis.localStorage?.getItem(KEY) === "1";
  }

  #keep(yes: boolean) {
    this.given = yes;
    if (this.#demo) return;
    try {
      if (yes) globalThis.localStorage?.setItem(KEY, "1");
      else globalThis.localStorage?.removeItem(KEY);
    } catch {
      // Speicher gesperrt: Dann gilt die Antwort bis zum Beenden.
    }
  }
}

export const consent = new Consent();
