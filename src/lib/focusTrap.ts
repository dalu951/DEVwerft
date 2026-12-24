// Tastatur in Dialogen: Der Fokus geht hinein, bleibt drin, solange der Dialog offen
// ist, und kehrt danach dorthin zurück, wo er war. Jeder Dialog der App nutzt das,
// auch die Befehlspalette (ADR-0085).

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';

/** Offene Dialoge, der oberste zuletzt. Nur ihm gehören die Tasten. */
const open: object[] = [];

export const dialogOpen = () => open.length > 0;

/**
 * Wohin der Tabulator springt, wenn er sonst den Dialog verließe. `null`: Der
 * Browser geht von selbst richtig weiter.
 */
export function wrap<T>(items: readonly T[], current: T | null, back: boolean): T | null {
  if (!items.length) return null;
  const at = current === null ? -1 : items.indexOf(current);
  if (back) return at <= 0 ? items[items.length - 1] : null;
  return at === items.length - 1 ? items[0] : null;
}

/** Unter Linux heißt Umschalt+Tab in der Webansicht „Unidentified“, nur `code` stimmt. */
export const isTab = (event: Pick<KeyboardEvent, "key" | "code">) => event.key === "Tab" || event.code === "Tab";

/**
 * `use:takeFocus`: Das Feld bekommt den Fokus, sobald es erscheint. Das Attribut `autofocus` tut
 * das unter Windows nicht, wenn schon etwas den Fokus hat, etwa der Knopf, der das Feld öffnet.
 */
export const takeFocus = (field: HTMLElement) => field.focus();

/** Hält den Fokus in `panel`. Der Rückgabewert beendet das. */
export function trapFocus(panel: HTMLElement, onClose: () => void): () => void {
  const self = {};
  open.push(self);
  const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  if (!panel.contains(previous)) (panel.querySelector<HTMLElement>(FOCUSABLE) ?? panel).focus();

  const onKeyDown = (event: KeyboardEvent) => {
    if (open[open.length - 1] !== self) return;
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (isTab(event)) {
      const items = [...panel.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.getClientRects().length > 0);
      const active = document.activeElement;
      const inside = active instanceof HTMLElement && panel.contains(active);
      // Ohne Bedienelemente bleibt der Fokus auf dem Dialog selbst.
      const next = items.length ? wrap(items, inside ? active : null, event.shiftKey) : panel;
      const lost = inside ? null : items[0];
      const target = next ?? lost;
      if (!target) return;
      event.preventDefault();
      target.focus();
    }
  };
  window.addEventListener("keydown", onKeyDown, true);
  return () => {
    window.removeEventListener("keydown", onKeyDown, true);
    open.splice(open.indexOf(self), 1);
    if (previous?.isConnected) previous.focus();
  };
}
