import { describe, expect, it, vi } from "vitest";
import { LazyCache } from "./lazy";

describe("LazyCache", () => {
  it("lädt einen Eintrag nur einmal und liefert ihn danach synchron aus dem Cache", async () => {
    const cache = new LazyCache<string>();
    const loader = vi.fn(async () => "ok");

    expect(cache.get("a")).toBeUndefined();
    expect(await cache.load("a", loader)).toBe("ok");
    expect(cache.get("a")).toBe("ok");
    expect(await cache.load("a", loader)).toBe("ok");
    expect(loader).toHaveBeenCalledTimes(1);
  });

  it("bündelt gleichzeitige Ladeaufrufe für denselben Schlüssel", async () => {
    const cache = new LazyCache<number>();
    let resolve!: (v: number) => void;
    const loader = vi.fn(() => new Promise<number>((r) => (resolve = r)));

    const p1 = cache.load("view", loader);
    const p2 = cache.load("view", loader);
    expect(loader).toHaveBeenCalledTimes(1);
    expect(p1).toBe(p2);

    resolve(42);
    expect(await Promise.all([p1, p2])).toEqual([42, 42]);
    expect(cache.get("view")).toBe(42);
  });

  it("gibt fehlgeschlagene Ladevorgänge für einen Neuversuch frei", async () => {
    const cache = new LazyCache<string>();
    const loader = vi
      .fn<() => Promise<string>>()
      .mockRejectedValueOnce(new Error("Netzwerk"))
      .mockResolvedValueOnce("fertig");

    await expect(cache.load("x", loader)).rejects.toThrow("Netzwerk");
    expect(cache.get("x")).toBeUndefined();
    expect(await cache.load("x", loader)).toBe("fertig");
    expect(loader).toHaveBeenCalledTimes(2);
  });

  it("leert einzelne oder alle Einträge", async () => {
    const cache = new LazyCache<string>();
    await cache.load("a", async () => "1");
    await cache.load("b", async () => "2");

    cache.clear("a");
    expect(cache.get("a")).toBeUndefined();
    expect(cache.get("b")).toBe("2");

    cache.clear();
    expect(cache.get("b")).toBeUndefined();
  });
});
