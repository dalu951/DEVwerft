import { beforeEach, describe, expect, it } from "vitest";
import { ONBOARDING_KEY, move, onboarding, shouldShow } from "./onboarding.svelte";

class MemoryStorage {
  private data = new Map<string, string>();
  getItem(k: string) {
    return this.data.get(k) ?? null;
  }
  setItem(k: string, v: string) {
    this.data.set(k, v);
  }
  removeItem(k: string) {
    this.data.delete(k);
  }
}

describe("shouldShow", () => {
  it("nur beim ersten Start ohne Projekte", () => {
    expect(shouldShow(false, 0)).toBe(true);
    expect(shouldShow(true, 0)).toBe(false);
    expect(shouldShow(false, 2)).toBe(false);
  });
});

describe("move", () => {
  it("geht vor und zurück und bleibt an den Rändern", () => {
    expect(move("language", 1)).toBe("agents");
    expect(move("agents", -1)).toBe("language");
    expect(move("language", -1)).toBe("language");
    expect(move("done", 1)).toBe("done");
  });
});

describe("onboarding", () => {
  beforeEach(() => {
    (globalThis as { localStorage?: unknown }).localStorage = new MemoryStorage();
    onboarding.open = false;
  });

  it("öffnet sich beim ersten Start und merkt sich das Ende", () => {
    onboarding.check(0);
    expect(onboarding.open).toBe(true);
    expect(onboarding.step).toBe("language");
    onboarding.next();
    expect(onboarding.step).toBe("agents");
    onboarding.finish();
    expect(onboarding.open).toBe(false);
    expect(globalThis.localStorage.getItem(ONBOARDING_KEY)).toBe("done");
    onboarding.check(0);
    expect(onboarding.open).toBe(false);
  });

  it("bleibt für bestehende Nutzer zu und fragt nie wieder", () => {
    onboarding.check(3);
    expect(onboarding.open).toBe(false);
    expect(onboarding.done).toBe(true);
  });

  it("lässt sich jederzeit neu starten", () => {
    onboarding.finish();
    onboarding.start();
    expect(onboarding.open).toBe(true);
    expect(onboarding.step).toBe("language");
  });
});
