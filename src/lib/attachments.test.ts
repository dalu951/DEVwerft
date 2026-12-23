import { beforeEach, describe, expect, it, vi } from "vitest";
import { AttachmentDraft, MAX_FILES, hidesContent, pastedFiles, targetOf, type Attachment } from "./attachments.svelte";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: class {} }));

const image = (name: string): Attachment => ({ name, kind: "image", bytes: 3 });
const calls = (command: string) => invoke.mock.calls.filter(([c]) => c === command).map(([, args]) => args);

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    switch (command) {
      case "attachments_add":
        return { added: (args.paths as string[]).map((p) => image(p.split("/").pop()!)), problems: [] };
      case "attachments_paste":
        return image(args.name as string);
      case "attachments_list":
        return [image("a.png"), image("b.png")];
      case "attachments_preview":
        return `data:${args.name}`;
    }
  });
});

describe("Entwurf mit Anhängen", () => {
  it("nennt beim Start nur Ordner und Namen", async () => {
    const draft = new AttachmentDraft();
    expect(draft.selection()).toBeNull();
    await draft.addPaths(["/home/x/bild.png"]);
    await draft.addFiles([new File([new Uint8Array([1, 2, 255])], "image.png")]);
    expect(draft.selection()).toEqual({ set: draft.set, files: ["bild.png", "image.png"] });
    expect(calls("attachments_paste")[0].data).toBe("AQL/");
    expect(draft.pending).toBe(0);
    await vi.waitFor(() => expect(draft.previews["bild.png"]).toBe("data:bild.png"));
  });

  it("nimmt höchstens zehn Dateien und sagt es", async () => {
    const draft = new AttachmentDraft();
    await draft.addPaths(Array.from({ length: MAX_FILES + 2 }, (_, i) => `/x/${i}.png`));
    expect(draft.files).toHaveLength(MAX_FILES);
    expect(draft.problems).toHaveLength(1);
    await draft.addPaths(["/x/neu.png"]);
    expect(calls("attachments_add")).toHaveLength(1);
    await draft.remove("0.png");
    await draft.addPaths(["/x/neu.png"]);
    expect(draft.files.at(-1)?.name).toBe("neu.png");
    expect(draft.problems).toEqual([]);
  });

  it("zeigt Fehler und bleibt benutzbar", async () => {
    invoke.mockRejectedValueOnce("zu groß");
    const draft = new AttachmentDraft();
    await draft.addPaths(["/x/a.png"]);
    expect(draft.problems).toEqual(["zu groß"]);
    expect(draft.pending).toBe(0);
  });

  it("löscht nur, was zu keinem früheren Auftrag gehört", async () => {
    const draft = new AttachmentDraft();
    await draft.restore({ set: "alt", files: ["b.png"] });
    expect(draft.selection()).toEqual({ set: "alt", files: ["b.png"] });
    await draft.addPaths(["/x/neu.png"]);
    await draft.remove("b.png");
    await draft.remove("neu.png");
    expect(calls("attachments_remove")).toEqual([{ set: "alt", name: "neu.png" }]);
  });

  it("bleibt in einer Unterhaltung beim selben Ordner", async () => {
    const draft = new AttachmentDraft();
    const set = draft.set;
    await draft.addPaths(["/x/a.png"]);
    draft.reset(set);
    expect([draft.set, draft.selection()]).toEqual([set, null]);
    await draft.restore(null);
    expect(draft.set).not.toBe(set);
  });

  it("verwirft, was erst nach einem Wechsel fertig wird", async () => {
    const draft = new AttachmentDraft();
    const adding = draft.addPaths(["/x/a.png"]);
    draft.reset();
    await adding;
    expect(draft.files).toEqual([]);
  });
});

describe("Zwischenablage", () => {
  const data = (names: string[], text = "") =>
    ({ files: names.map((n) => new File(["x"], n)), getData: () => text }) as unknown as DataTransfer;

  it("nimmt Bilder, aber nicht das Abbild einer kopierten Tabelle", () => {
    expect(pastedFiles(null)).toEqual([]);
    expect(pastedFiles(data(["image.png"]))).toHaveLength(1);
    expect(pastedFiles(data(["image.png"], "Name\tWert"))).toEqual([]);
  });

  it("erkennt im Dateimanager kopierte Dateien", () => {
    expect(pastedFiles(data(["Mein Bild.png"], "Mein Bild.png"))).toHaveLength(1);
    expect(pastedFiles(data(["Mein Bild.png"], "file:///home/x/Mein%20Bild.png\n"))).toHaveLength(1);
    expect(pastedFiles(data(["a.png"], "100% fertig"))).toEqual([]);
  });
});

describe("Zwischenablage unter Linux", () => {
  const data = (text: string, files: File[] = []) => ({ files, getData: () => text }) as unknown as DataTransfer;

  it("fragt nur nach, wenn die Seite nichts Brauchbares bekam", () => {
    expect(hidesContent(null)).toBe(false);
    expect(hidesContent(data(""))).toBe(true);
    expect(hidesContent(data("file:///home/x/a.png\n"))).toBe(true);
    expect(hidesContent(data("Text"))).toBe(false);
    expect(hidesContent(data("", [new File(["x"], "a.png")]))).toBe(false);
  });

  it("übernimmt, was die App dort findet", async () => {
    invoke.mockResolvedValueOnce({ added: [image("bild.png")], problems: [] });
    const draft = new AttachmentDraft();
    await draft.addClipboard();
    expect(draft.selection()?.files).toEqual(["bild.png"]);
  });
});

describe("Hineinziehen", () => {
  const spot = (top: number) => ({ top, rect: { left: 0, right: 100, top, bottom: top + 50 } });

  it("trifft das einzige Feld überall, sonst das unter dem Zeiger", () => {
    expect(targetOf([], 5, 5, 1)).toBeNull();
    expect(targetOf([spot(0)], 900, 900, 1)?.top).toBe(0);
    const two = [spot(0), spot(200)];
    expect(targetOf(two, 100, 420, 2)?.top).toBe(200);
    expect(targetOf(two, 100, 300, 2)).toBeNull();
  });
});
