import { SvelteSet } from "svelte/reactivity";
import { invoke } from "#lib/tauri";
import type { HarnessKind } from "#lib/harness";
import { newHistoryId } from "#lib/history";
import { t } from "#lib/i18n/index.svelte";

// Bilder und Dateien an Aufträgen (ADR-0065). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/attachments und src-tauri/src/commands/attachments.rs.

export type AttachmentKind = "image" | "pdf" | "text" | "other";

export interface Attachment {
  name: string;
  kind: AttachmentKind;
  bytes: number;
}

/** Was ein Auftrag mitbringt: der Ordner und die Namen darin, nie ein Pfad. */
export interface Selection {
  set: string;
  files: string[];
}

export const MAX_FILES = 10;

export const attachmentsApi = {
  add: (set: string, paths: string[]) =>
    invoke<{ added: Attachment[]; problems: string[] }>("attachments_add", { set, paths }),
  paste: (set: string, name: string, data: string) => invoke<Attachment>("attachments_paste", { set, name, data }),
  /** Bild oder Dateien aus der Zwischenablage, wenn die Seite sie nicht bekommt. */
  clipboard: (set: string) => invoke<{ added: Attachment[]; problems: string[] }>("attachments_clipboard", { set }),
  list: (set: string) => invoke<Attachment[]>("attachments_list", { set }),
  remove: (set: string, name: string) => invoke<void>("attachments_remove", { set, name }),
  preview: (set: string, name: string) => invoke<string | null>("attachments_preview", { set, name }),
  /** Ob Bilder beim Modell dieses Agenten ankommen. `null`: nicht bekannt. */
  images: (harness: HarnessKind) => invoke<boolean | null>("attachments_images", { harness }),
  /** Probiert es mit einem festen Beispielbild aus und merkt sich die Antwort. */
  checkImages: (id: string) => invoke<boolean | null>("models_check_images", { id }),
};

async function base64(file: Blob): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  // In Stücken, weil ein Aufruf nur begrenzt viele Werte annimmt.
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

/** Die Anhänge eines Auftrags, der gerade geschrieben wird. */
export class AttachmentDraft {
  set = $state(newHistoryId());
  files = $state<Attachment[]>([]);
  previews = $state<Record<string, string>>({});
  problems = $state<string[]>([]);
  /** Laufende Übernahmen. Solange fehlt dem Auftrag noch etwas. */
  pending = $state(0);
  /** Gehören schon zu einem früheren Auftrag und bleiben deshalb liegen. */
  #kept = new SvelteSet<string>();

  async addPaths(paths: string[]) {
    const room = this.#room(paths);
    if (room.length === 0) return;
    await this.#take(async (set) => {
      const { added, problems } = await attachmentsApi.add(set, room);
      this.problems.push(...problems);
      return added;
    });
  }

  async addFiles(files: File[]) {
    for (const file of this.#room(files)) {
      await this.#take(async (set) => [await attachmentsApi.paste(set, file.name || "image", await base64(file))]);
    }
  }

  async addClipboard() {
    if (this.#room([1]).length === 0) return;
    await this.#take(async (set) => {
      const { added, problems } = await attachmentsApi.clipboard(set);
      const room = Math.max(0, MAX_FILES - this.files.length);
      if (added.length > room) problems.push(t("attach.tooMany", { max: MAX_FILES }));
      this.problems.push(...problems);
      return added.slice(0, room);
    });
  }

  async remove(name: string) {
    this.files = this.files.filter((f) => f.name !== name);
    delete this.previews[name];
    if (!this.#kept.has(name)) await attachmentsApi.remove(this.set, name).catch(() => {});
  }

  /** Angaben für den Start, `null` ohne Anhänge. */
  selection(): Selection | null {
    return this.files.length > 0 ? { set: this.set, files: this.files.map((f) => f.name) } : null;
  }

  /** Der Auftrag ist gestartet: Was dabei ist, darf „Entfernen“ nicht mehr löschen. */
  sent() {
    for (const file of this.files) this.#kept.add(file.name);
  }

  /** Beginnt von vorn, in derselben Unterhaltung mit deren Ordner `set`. */
  reset(set: string | null = null) {
    this.set = set ?? newHistoryId();
    this.files = [];
    this.previews = {};
    this.problems = [];
    this.#kept.clear();
  }

  /** Übernimmt die Anhänge eines früheren Auftrags. */
  async restore(chosen: Selection | null | undefined) {
    this.reset(chosen?.set);
    if (!chosen) return;
    const found = await attachmentsApi.list(chosen.set).catch(() => []);
    if (this.set !== chosen.set) return;
    this.files = found.filter((f) => chosen.files.includes(f.name));
    this.sent();
    await this.#show(this.files);
  }

  #room<T>(wanted: T[]): T[] {
    const free = Math.max(0, MAX_FILES - this.files.length - this.pending);
    this.problems = wanted.length > free ? [t("attach.tooMany", { max: MAX_FILES })] : [];
    return wanted.slice(0, free);
  }

  async #take(add: (set: string) => Promise<Attachment[]>) {
    const set = this.set;
    this.pending += 1;
    try {
      const added = await add(set);
      // Inzwischen kann ein anderer Auftrag an der Reihe sein.
      if (this.set !== set) return;
      this.files.push(...added);
      void this.#show(added);
    } catch (err) {
      this.problems.push(String(err));
    } finally {
      this.pending -= 1;
    }
  }

  async #show(files: Attachment[]) {
    const set = this.set;
    for (const { name, kind } of files) {
      if (kind !== "image") continue;
      const url = await attachmentsApi.preview(set, name).catch(() => null);
      if (url && this.set === set && this.files.some((f) => f.name === name)) this.previews[name] = url;
    }
  }
}

/**
 * Dateien aus der Zwischenablage. Tabellen und Texte bringen oft zusätzlich ein
 * Bild von sich mit; dann ist der Text gemeint. Beim Kopieren im Dateimanager
 * ist der Text dagegen nur der Name oder Pfad.
 */
export function pastedFiles(data: DataTransfer | null): File[] {
  const files = [...(data?.files ?? [])];
  const lines = (data?.getData("text/plain") ?? "").split(/\r?\n/).filter((l) => l.trim());
  const onlyNames = lines.every((line) => files.some((f) => decode(line).endsWith(f.name)));
  return onlyNames ? files : [];
}

/**
 * Kam beim Einfügen gar nichts an oder nur die Adressen von Dateien? Dann
 * verschweigt WebKitGTK (Linux) den Inhalt, und die App muss selbst nachsehen.
 */
export function hidesContent(data: DataTransfer | null): boolean {
  if (!data || data.files.length > 0) return false;
  const lines = data.getData("text/plain").split(/\r?\n/).filter((l) => l.trim());
  return lines.every((line) => line.startsWith("file://"));
}

function decode(line: string): string {
  try {
    return decodeURIComponent(line.trim());
  } catch {
    return line.trim();
  }
}

interface Spot {
  rect: Pick<DOMRect, "left" | "right" | "top" | "bottom">;
}

/**
 * Welches Feld ist gemeint, wenn Dateien übers Fenster gezogen werden? Gibt es
 * nur eines, gilt das ganze Fenster. `scale` rechnet `x` und `y` in Bildpunkte der
 * Seite um.
 */
export function targetOf<T extends Spot>(spots: T[], x: number, y: number, scale: number): T | null {
  if (spots.length <= 1) return spots[0] ?? null;
  const [left, top] = [x / scale, y / scale];
  return spots.find(({ rect: r }) => left >= r.left && left <= r.right && top >= r.top && top <= r.bottom) ?? null;
}
