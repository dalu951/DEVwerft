import { Refused } from "#lib/companion";
import { i18n, t } from "#lib/i18n/index.svelte";
import { suggestName } from "#lib/journey";
import { byteLength, shrink } from "#lib/photo";
import type { Asker } from "#lib/talk.svelte";

// Ein neues Produkt vom Handy (ADR-0126). Der Entwurf übersteht Funklöcher und das
// Ende der App. Seine Kennung bleibt bei jedem Versuch gleich, darum entsteht am
// Rechner nie ein zweites Projekt.

export const MAX_PHOTOS = 3;
/** Zeichen Base64 je Stück, durch vier teilbar. Mehr passt nicht sicher in eine Nachricht. */
const PIECE = 160_000;
const KEY = "devwerft.companion.new-product";

export interface Photo {
  id: string;
  /** JPEG in Base64. */
  data: string;
}

interface Answer {
  project?: string;
  missing?: string[];
}

/** Zufällig, auch wo es `crypto.randomUUID` nicht gibt. */
function random(bytes: number): string {
  const all = crypto.getRandomValues(new Uint8Array(bytes));
  return Array.from(all, (b) => b.toString(16).padStart(2, "0")).join("");
}

const reason = (err: unknown) => String(err).replace(/^Error: /, "");

export class NewProduct {
  idea = $state("");
  typedName = $state<string | null>(null);
  photos = $state.raw<Photo[]>([]);
  busy = $state(false);
  error = $state<string | null>(null);
  /** Abgeschickt, aber ohne Antwort. Bis dahin ändert sich nichts mehr daran. */
  sent = $state(false);
  readonly name = $derived(this.typedName ?? suggestName(this.idea));
  readonly ready = $derived(!this.busy && this.idea.trim() !== "" && this.name.trim() !== "");
  #key = random(16);
  /** Kennungen der abgeschickten Fotos. Nach einem Neustart fehlen ihre Bilder. */
  #sentPhotos: string[] = [];
  #ask: Asker;
  #keep: boolean;
  #shrink: (file: Blob) => Promise<string>;

  /** `keep`: den Entwurf auf dem Handy merken. Die Vorführung tut das nicht. */
  constructor(ask: Asker, keep = true, small = shrink) {
    this.#ask = ask;
    this.#keep = keep;
    this.#shrink = small;
    if (keep) this.#load();
  }

  async attach(files: Iterable<Blob>) {
    this.error = null;
    this.busy = true;
    try {
      for (const file of files) {
        if (this.photos.length >= MAX_PHOTOS) {
          this.error = t("begin.tooMany", { count: MAX_PHOTOS });
          break;
        }
        this.photos = [...this.photos, { id: random(8), data: await this.#shrink(file) }];
      }
    } catch {
      this.error = t("begin.unreadable");
    } finally {
      this.busy = false;
    }
  }

  detach(id: string) {
    this.photos = this.photos.filter((p) => p.id !== id);
  }

  /** Schickt die Idee ab. Liefert die Kennung des Projekts, sobald es steht. */
  async send(): Promise<string | null> {
    if (!this.ready) return null;
    this.busy = true;
    this.error = null;
    if (!this.sent) this.#sentPhotos = this.photos.map((p) => p.id);
    this.sent = true;
    this.save();
    try {
      const project = await this.#deliver();
      this.clear();
      return project;
    } catch (err) {
      this.error = reason(err);
      // Nur eine Antwort des Rechners klärt, dass nichts entstanden ist.
      if (err instanceof Refused) this.sent = false;
      this.save();
      return null;
    } finally {
      this.busy = false;
    }
  }

  async #deliver(): Promise<string> {
    const idea = {
      what: "begin" as const,
      key: this.#key,
      name: this.name.trim(),
      idea: this.idea.trim(),
      language: i18n.locale,
      photos: this.#sentPhotos,
    };
    const first = await this.#ask<Answer>(idea);
    if (first.project) return first.project;
    for (const id of first.missing ?? []) {
      const photo = this.photos.find((p) => p.id === id);
      if (!photo) throw new Refused(t("begin.photosGone"));
      await this.#upload(photo);
    }
    const second = await this.#ask<Answer>(idea);
    if (second.project) return second.project;
    throw new Refused(t("begin.photosLost"));
  }

  async #upload({ id, data }: Photo) {
    const total = byteLength(data);
    for (let at = 0; at < data.length; at += PIECE) {
      await this.#ask({ what: "begin-photo", key: this.#key, photo: id, from: (at / 4) * 3, total, data: data.slice(at, at + PIECE) });
    }
  }

  /** Verwirft den Entwurf. Der nächste ist eine neue Idee. */
  clear() {
    this.idea = "";
    this.typedName = null;
    this.photos = [];
    this.sent = false;
    this.error = null;
    this.#sentPhotos = [];
    this.#key = random(16);
    this.save();
  }

  save() {
    if (!this.#keep) return;
    try {
      if (!this.idea.trim()) return globalThis.localStorage?.removeItem(KEY);
      const { idea, typedName, sent } = this;
      globalThis.localStorage?.setItem(KEY, JSON.stringify({ key: this.#key, idea, typedName, sent, photos: this.#sentPhotos }));
    } catch {
      // Speicher voll oder gesperrt: Dann hält der Entwurf bis zum Ende der App.
    }
  }

  #load() {
    try {
      const kept = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "null");
      if (typeof kept?.key !== "string" || typeof kept.idea !== "string") return;
      this.#key = kept.key;
      this.idea = kept.idea;
      this.typedName = kept.typedName ?? null;
      this.sent = kept.sent === true;
      this.#sentPhotos = this.sent && Array.isArray(kept.photos) ? kept.photos : [];
    } catch {
      // Beschädigt: neu anfangen.
    }
  }
}
