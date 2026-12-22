export type ThemeMode = "system" | "light" | "dark";

export const THEME_KEY = "devwerft.theme";

/** Wandelt gespeicherte Werte sicher in einen gültigen ThemeMode um. */
export function parseTheme(raw: string | null | undefined): ThemeMode {
  if (raw === "light" || raw === "dark" || raw === "system") return raw;
  return "system";
}

/** Ermittelt, ob die Oberfläche aktuell dunkel dargestellt wird. */
export function resolveTheme(mode: ThemeMode, systemDark: boolean): "light" | "dark" {
  return mode === "system" ? (systemDark ? "dark" : "light") : mode;
}

function systemPrefersDark(): boolean {
  return typeof matchMedia !== "undefined" && matchMedia("(prefers-color-scheme: dark)").matches;
}

function applyTheme(mode: ThemeMode): void {
  const root = globalThis.document?.documentElement;
  if (!root) return;
  if (mode === "system") {
    root.removeAttribute("data-theme");
    root.style.colorScheme = systemPrefersDark() ? "dark" : "light";
  } else {
    root.setAttribute("data-theme", mode);
    root.style.colorScheme = mode;
  }
}

class ThemeState {
  mode = $state<ThemeMode>(parseTheme(globalThis.localStorage?.getItem(THEME_KEY)));
  #unlisten: (() => void) | null = null;

  #watchSystem(): void {
    this.#unlisten?.();
    this.#unlisten = null;
    if (this.mode !== "system" || typeof matchMedia === "undefined") return;
    const mq = matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => {
      if (this.mode === "system") applyTheme("system");
    };
    mq.addEventListener?.("change", onChange);
    this.#unlisten = () => mq.removeEventListener?.("change", onChange);
  }

  init(): void {
    this.mode = parseTheme(globalThis.localStorage?.getItem(THEME_KEY));
    applyTheme(this.mode);
    this.#watchSystem();
  }

  set(next: ThemeMode): void {
    this.mode = next;
    globalThis.localStorage?.setItem(THEME_KEY, next);
    applyTheme(next);
    this.#watchSystem();
  }

  dispose(): void {
    this.#unlisten?.();
    this.#unlisten = null;
  }

  resolved(): "light" | "dark" {
    return resolveTheme(this.mode, systemPrefersDark());
  }
}

export const theme = new ThemeState();
