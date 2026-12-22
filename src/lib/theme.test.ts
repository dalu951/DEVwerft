import { afterEach, describe, expect, it, vi } from "vitest";
import { parseTheme, resolveTheme, theme } from "./theme.svelte";

afterEach(() => {
  theme.dispose();
  vi.unstubAllGlobals();
});

describe("Erscheinungsbild", () => {
  it("akzeptiert gültige Modi und fällt sonst auf system zurück", () => {
    expect(parseTheme("light")).toBe("light");
    expect(parseTheme("dark")).toBe("dark");
    expect(parseTheme("system")).toBe("system");
    expect(parseTheme("sepia")).toBe("system");
    expect(parseTheme(null)).toBe("system");
    expect(parseTheme(undefined)).toBe("system");
  });

  it("löst system anhand des Betriebssystems auf", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });

  it("reagiert im system-Modus auf OS-Theme-Wechsel über matchMedia", () => {
    let dark = false;
    const listeners: Array<() => void> = [];
    const style = { colorScheme: "" };
    const attrs = new Map<string, string>();

    vi.stubGlobal("document", {
      documentElement: {
        style,
        setAttribute: (k: string, v: string) => attrs.set(k, v),
        removeAttribute: (k: string) => attrs.delete(k),
      },
    });
    vi.stubGlobal("localStorage", {
      getItem: () => "system",
      setItem: () => {},
    });
    vi.stubGlobal("matchMedia", () => ({
      get matches() {
        return dark;
      },
      addEventListener: (_e: string, cb: () => void) => listeners.push(cb),
      removeEventListener: (_e: string, cb: () => void) => {
        const idx = listeners.indexOf(cb);
        if (idx >= 0) listeners.splice(idx, 1);
      },
    }));

    theme.init();
    expect(style.colorScheme).toBe("light");
    expect(attrs.has("data-theme")).toBe(false);
    expect(listeners).toHaveLength(1);

    dark = true;
    listeners[0]();
    expect(style.colorScheme).toBe("dark");

    theme.set("light");
    expect(attrs.get("data-theme")).toBe("light");
    expect(listeners).toHaveLength(0);
  });
});
