// Links zum Weitergeben. Der Code steht hinter dem `#`, so schickt ihn der Browser nie mit.
import { element } from "./api.js";

/** Der Code aus der geöffneten Adresse, etwa `#invite=…`. Danach steht er nicht mehr im Verlauf. */
export function takeCode() {
  const found = /^#(invite|reset|mail|stop)=([\w-]{1,200})$/.exec(location.hash);
  if (!found) return null;
  history.replaceState(null, "", location.pathname);
  return { kind: found[1], code: found[2] };
}

const LOCAL = ["localhost", "127.0.0.1", "[::1]"];

/** Zeigt einen Link mit Knopf zum Kopieren. */
export function showLink(place, { kind, code, until, text }) {
  const field = element("input", { readonly: "", value: `${location.origin}/#${kind}=${code}` });
  const done = element("p", { class: "muted", role: "status" });
  const copy = async () => {
    field.select();
    try {
      await navigator.clipboard.writeText(field.value);
      done.textContent = "Kopiert.";
    } catch {
      done.textContent = "Der Link ist markiert. Kopiere ihn mit Strg+C oder Cmd+C.";
    }
  };
  const day = new Date(until).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" });
  place.replaceChildren(
    element("label", { class: "field" }, text, field),
    element("p", { class: "muted" }, `Gilt bis ${day}. Gib ihn nur an Menschen weiter, denen du vertraust.`),
    ...(LOCAL.includes(location.hostname)
      ? [element("p", { class: "muted" }, "Diese Adresse öffnet sich nur an diesem Rechner. Für andere Geräte muss die App auf einem Server laufen.")]
      : []),
    element("button", { type: "button", onclick: copy }, "Link kopieren"),
    done,
  );
}
