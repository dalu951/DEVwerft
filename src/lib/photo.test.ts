import { afterEach, describe, expect, it, vi } from "vitest";
import { byteLength, fitted, shrink } from "#lib/photo";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("photo-Hilfsfunktionen", () => {
  it("berechnet verkleinerte Maße mit längster Seite höchstens 1600", () => {
    expect(fitted(800, 600)).toEqual([800, 600]);
    expect(fitted(1600, 1200)).toEqual([1600, 1200]);
    expect(fitted(3200, 1600)).toEqual([1600, 800]);
    expect(fitted(1200, 2400)).toEqual([800, 1600]);
    expect(fitted(4000, 4000)).toEqual([1600, 1600]);
    expect(fitted(16000, 4)).toEqual([1600, 1]);
    expect(fitted(4, 16000)).toEqual([1, 1600]);
    expect(fitted(0, 0)).toEqual([1, 1]);
  });

  it("ermittelt die Byte-Länge hinter Base64-Daten", () => {
    expect(byteLength("")).toBe(0);
    expect(byteLength("YWJj")).toBe(3);
    expect(byteLength("YWI=")).toBe(2);
    expect(byteLength("YQ==")).toBe(1);
    expect(byteLength("SGVsbG8gd29ybGQ=")).toBe(11);
  });

  it("verkleinert ein Foto auf JPEG-Base64 mit weißem Hintergrund und gibt das Bitmap frei", async () => {
    const close = vi.fn();
    const bitmap = { width: 3200, height: 1600, close };
    const createImageBitmap = vi.fn().mockResolvedValue(bitmap);

    const fillRect = vi.fn();
    const drawImage = vi.fn();
    const context = { fillStyle: "", fillRect, drawImage };
    const toDataURL = vi.fn().mockReturnValue("data:image/jpeg;base64,aGVsbG8=");
    const canvas = {
      width: 0,
      height: 0,
      getContext: vi.fn().mockReturnValue(context),
      toDataURL,
    };
    const createElement = vi.fn().mockReturnValue(canvas);

    vi.stubGlobal("createImageBitmap", createImageBitmap);
    vi.stubGlobal("document", { createElement });

    const file = new Blob(["bild"], { type: "image/png" });
    const result = await shrink(file);

    expect(result).toBe("aGVsbG8=");
    expect(createImageBitmap).toHaveBeenCalledWith(file, { imageOrientation: "from-image" });
    expect(createElement).toHaveBeenCalledWith("canvas");
    expect(canvas.width).toBe(1600);
    expect(canvas.height).toBe(800);
    expect(canvas.getContext).toHaveBeenCalledWith("2d");
    expect(context.fillStyle).toBe("#fff");
    expect(fillRect).toHaveBeenCalledWith(0, 0, 1600, 800);
    expect(drawImage).toHaveBeenCalledWith(bitmap, 0, 0, 1600, 800);
    expect(fillRect.mock.invocationCallOrder[0]).toBeLessThan(drawImage.mock.invocationCallOrder[0]);
    expect(close).toHaveBeenCalledOnce();
    expect(toDataURL).toHaveBeenCalledWith("image/jpeg", 0.85);
  });

  it("reicht Fehler beim Lesen der Bilddatei weiter", async () => {
    vi.stubGlobal("createImageBitmap", vi.fn().mockRejectedValue(new Error("kaputt")));
    await expect(shrink(new Blob(["defekt"]))).rejects.toThrow("kaputt");
  });
});
