// Fotos fürs Schicken an den Rechner (ADR-0126): verkleinert und neu gespeichert.
// Dabei fallen Ort und Kameradaten weg, die im Original stehen.

/** Mehr sieht auch ein Modell nicht. */
const SIDE = 1600;
const QUALITY = 0.85;

/** Neue Maße, die längere Seite höchstens `SIDE`. */
export function fitted(width: number, height: number): [number, number] {
  const scale = Math.min(1, SIDE / Math.max(width, height));
  return [Math.max(1, Math.round(width * scale)), Math.max(1, Math.round(height * scale))];
}

/** Bytes hinter einem Base64-Text. */
export const byteLength = (data: string): number => (data.length / 4) * 3 - (data.match(/=+$/)?.[0].length ?? 0);

/** Das Foto als JPEG in Base64. Scheitert, wenn das Handy die Datei nicht lesen kann. */
export async function shrink(file: Blob): Promise<string> {
  const image = await createImageBitmap(file, { imageOrientation: "from-image" });
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = fitted(image.width, image.height);
  const paint = canvas.getContext("2d")!;
  // JPEG kennt keine Durchsicht, sonst würde sie schwarz.
  paint.fillStyle = "#fff";
  paint.fillRect(0, 0, canvas.width, canvas.height);
  paint.drawImage(image, 0, 0, canvas.width, canvas.height);
  image.close();
  const url = canvas.toDataURL("image/jpeg", QUALITY);
  return url.slice(url.indexOf(",") + 1);
}
