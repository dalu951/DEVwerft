// Aus Fotos verschwindet alles, was nicht zum Bild gehört, und nur geprüfte Arten kommen durch.
import assert from "node:assert/strict";
import test from "node:test";
import { crc32 } from "node:zlib";
import { readPhoto } from "../server/photos.js";
import { readLimit, readUpload } from "../server/storage.js";
import { GPS, jpeg, segment } from "./files.js";

const damaged = { status: 400 };
const clean = (data) => readPhoto(data).content;

test("JPEG: Aufnahmeort, Kommentar und Angehängtes sind weg, Bild und Farben bleiben", () => {
  const color = segment(0xe2, "ICC_PROFILE\0farben");
  const photo = jpeg(segment(0xe1, `Exif\0\0${GPS}`), segment(0xe2, `MPF\0${GPS}`), segment(0xed, GPS), segment(0xfe, GPS), color);
  const result = readPhoto(Buffer.concat([photo, Buffer.from(`noch ein Bild mit ${GPS}`)]));
  assert.equal(result.kind, "jpg");
  assert.deepEqual(result.content, jpeg(color));
  assert.deepEqual(clean(result.content), result.content);
});

test("PNG und WebP: Zusätze sind weg", () => {
  const part = (name, content = "") => {
    const body = Buffer.from(name + content, "latin1");
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(body.length - 4);
    sum.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, sum]);
  };
  const png = (...more) => Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), part("IHDR", "kopf"), ...more, part("IDAT", "bild"), part("IEND")]);
  assert.deepEqual(clean(Buffer.concat([png(part("eXIf", GPS), part("tEXt", GPS), part("iTXt", GPS)), Buffer.from(GPS)])), png());

  const chunk = (name, content) => {
    const size = Buffer.alloc(4);
    size.writeUInt32LE(content.length);
    return Buffer.concat([Buffer.from(name), size, Buffer.from(content), Buffer.alloc(content.length % 2)]);
  };
  const webp = (...parts) => chunk("RIFF", Buffer.concat([Buffer.from("WEBP"), ...parts]));
  const head = (flags) => chunk("VP8X", Buffer.from([flags, 0, 0, 0, 1, 0, 0, 1, 0, 0]));
  const image = chunk("VP8 ", Buffer.from("bild!"));
  assert.deepEqual(clean(webp(head(0b11100), image, chunk("EXIF", Buffer.from(GPS)), chunk("XMP ", Buffer.from(GPS)))), webp(head(0b10000), image));
  assert.throws(() => clean(webp(head(2), chunk("ANMF", Buffer.from("x")))), { status: 415 });
  assert.throws(() => clean(webp(head(0))), damaged);
  assert.throws(() => clean(webp(head(0), image).subarray(0, 30)), damaged);
  assert.throws(() => clean(png().subarray(0, 40)), damaged);
});

test("abgeschnittene oder verdrehte Fotos enden mit einer Meldung, nie mit einem Absturz", () => {
  const photo = jpeg(segment(0xe1, GPS));
  for (let end = 3; end < photo.length; end++) assert.throws(() => clean(photo.subarray(0, end)), damaged, `${end}`);
  assert.throws(() => clean(Buffer.from([0xff, 0xd8, 0xff, 0xe1, 0, 0, 0xff, 0xd9])), damaged);
});

test("es zählt der Inhalt, nicht der Name", () => {
  const page = Buffer.from("<!doctype html><script>alert(1)</script>");
  for (const name of ["seite.html", "bild.svg", "a.exe", "ohne", "foto.jpg", "foto.PNG", "beleg.pdf", "liste.xlsx", "foto.jpg.html", "foto.heic"]) {
    assert.throws(() => readUpload(name, page), { status: 415 }, name);
  }
  // Als Text ist es nur Text, und der wird gespeichert statt geöffnet.
  assert.deepEqual(readUpload("seite.txt", page), { name: "seite.txt", kind: "txt", content: page });
  assert.throws(() => readUpload("a.txt", Buffer.from([65, 0])), { status: 415 });
  assert.throws(() => readUpload("a.txt", Buffer.alloc(0)), damaged);
  assert.equal(readUpload("Beleg.PDF", Buffer.from("%PDF-1.7")).name, "Beleg.pdf");
  // Ein Foto bleibt eines, auch unter falschem Namen, und verliert den Aufnahmeort.
  assert.deepEqual(readUpload("geheim.txt", jpeg(segment(0xe1, GPS))), { name: "geheim.jpg", kind: "jpg", content: jpeg() });
});

test("Namen enthalten weder Pfade noch versteckte Zeichen", () => {
  const name = (given) => readUpload(given, Buffer.from("x")).name;
  assert.equal(name("../../server/app.txt"), ".. .. server app.txt");
  assert.equal(name("rechnung\u202Efdp\r\n.txt"), "rechnung fdp.txt");
  assert.equal(name("C:\\a.txt"), "C  a.txt");
  for (const bad of [undefined, null, " ", "x".repeat(201)]) assert.throws(() => name(bad), { status: 400 });
});

test("der Platz ist einstellbar", () => {
  assert.equal(readLimit({}), 1000);
  assert.equal(readLimit({ FILES_LIMIT_MB: "5000" }), 5000);
  for (const bad of ["0", "-1", "1.5", "viel"]) assert.throws(() => readLimit({ FILES_LIMIT_MB: bad }), /FILES_LIMIT_MB/);
});
