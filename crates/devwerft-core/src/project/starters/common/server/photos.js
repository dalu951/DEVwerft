// Entfernt aus Fotos alles, was nicht zum Bild gehört: Aufnahmeort, Kamera, Uhrzeit, Vorschaubilder und
// was hinter dem Bild steht. Übrig bleibt nur, was hier ausdrücklich erlaubt ist. Damit fällt auch
// weg, wie herum das Foto gehört. Die Seite dreht es deshalb vor dem Hochladen (`public/files.js`).
import { Problem } from "./http.js";

const damaged = () => new Problem(400, "Dieses Foto ist beschädigt.");
const starts = (data, text) => data.subarray(0, text.length).equals(Buffer.from(text, "latin1"));

const PNG = "\x89PNG\r\n\x1a\n";
const PNG_PARTS = new Set(["IHDR", "PLTE", "IDAT", "IEND", "tRNS", "gAMA", "cHRM", "sRGB", "iCCP", "sBIT", "pHYs"]);
const WEBP_IMAGE = new Set(["VP8 ", "VP8L"]);
const WEBP_PARTS = new Set([...WEBP_IMAGE, "VP8X", "ALPH", "ICCP"]);

const PHOTOS = {
  jpg: { type: "image/jpeg", is: (data) => starts(data, "\xff\xd8\xff"), clean: cleanJpeg },
  png: { type: "image/png", is: (data) => starts(data, PNG), clean: cleanPng },
  webp: { type: "image/webp", is: (data) => starts(data, "RIFF") && starts(data.subarray(8), "WEBP"), clean: cleanWebp },
};

/** Womit der Browser das Foto anzeigt. `null`, wenn es keines ist. */
export const photoType = (kind) => (Object.hasOwn(PHOTOS, kind) ? PHOTOS[kind].type : null);

/** Das gesäuberte Foto als `{ kind, content }`. Es zählt der Inhalt, nie der Name. `null`, wenn es keines ist. */
export function readPhoto(data) {
  const kind = Object.keys(PHOTOS).find((one) => PHOTOS[one].is(data));
  if (!kind) return null;
  try {
    return { kind, content: PHOTOS[kind].clean(data) };
  } catch (error) {
    // Eine Länge zeigt hinter das Ende.
    throw error instanceof RangeError ? damaged() : error;
  }
}

function cleanJpeg(data) {
  const parts = [data.subarray(0, 2)];
  let at = 2;
  for (;;) {
    while (data[at] === 0xff && data[at + 1] === 0xff) at++;
    if (data[at] !== 0xff) throw damaged();
    const marker = data[at + 1];
    if (marker === 0xd9) return Buffer.concat([...parts, data.subarray(at, at + 2)]);
    const end = at + 2 + data.readUInt16BE(at + 2);
    if (end < at + 4 || end > data.length) throw damaged();
    if (belongs(marker, data.subarray(at + 4, end))) parts.push(data.subarray(at, end));
    at = end;
    if (marker !== 0xda) continue;
    // Jetzt kommt das Bild selbst, bis zur nächsten echten Marke.
    for (;;) {
      at = data.indexOf(0xff, at);
      if (at < 0 || at + 1 >= data.length) throw damaged();
      const next = data[at + 1];
      if (next !== 0 && next !== 0xff && !(next >= 0xd0 && next <= 0xd7)) break;
      at += next === 0xff ? 1 : 2;
    }
    parts.push(data.subarray(end, at));
  }
}

/** Von den Zusätzen (E0 bis EF, FE) braucht das Bild nur Auflösung und Farben. */
function belongs(marker, content) {
  if (marker >= 0xc0 && marker <= 0xdf) return true;
  if (marker === 0xe0) return starts(content, "JFIF\0");
  if (marker === 0xe2) return starts(content, "ICC_PROFILE\0");
  return marker === 0xee && starts(content, "Adobe");
}

function cleanPng(data) {
  const parts = [data.subarray(0, 8)];
  for (let at = 8; ; ) {
    const name = data.toString("latin1", at + 4, at + 8);
    const end = at + 12 + data.readUInt32BE(at);
    if (end > data.length) throw damaged();
    if (PNG_PARTS.has(name)) parts.push(data.subarray(at, end));
    if (name === "IEND") return Buffer.concat(parts);
    at = end;
  }
}

function cleanWebp(data) {
  const total = 8 + data.readUInt32LE(4);
  if (total > data.length) throw damaged();
  const parts = [];
  let image = false;
  for (let at = 12; at < total; ) {
    const name = data.toString("latin1", at, at + 4);
    const size = data.readUInt32LE(at + 4);
    const end = at + 8 + size + (size % 2);
    if (end > total) throw damaged();
    if (name === "ANMF") throw new Problem(415, "Bewegte Bilder gehen hier nicht.");
    if (WEBP_PARTS.has(name)) {
      const part = Buffer.from(data.subarray(at, end));
      // Hier steht, ob es noch Angaben zur Aufnahme gibt.
      if (name === "VP8X" && size) part[8] &= ~0b1110;
      parts.push(part);
    }
    image ||= WEBP_IMAGE.has(name);
    at = end;
  }
  if (!image) throw damaged();
  const head = Buffer.from(data.subarray(0, 12));
  const content = Buffer.concat([head, ...parts]);
  content.writeUInt32LE(content.length - 8, 4);
  return content;
}
