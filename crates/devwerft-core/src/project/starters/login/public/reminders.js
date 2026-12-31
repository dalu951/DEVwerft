// Zu jedem Eintrag: „Erinnern“ mit Datum und Uhrzeit.
import { call, element } from "./api.js";
import { extendRows, run } from "./entries.js";

let reminders = new Map();

/** So schreibt das Eingabefeld eine Zeit, in der Uhrzeit dieses Geräts. */
function local(date) {
  const two = (number) => String(number).padStart(2, "0");
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}T${two(date.getHours())}:${two(date.getMinutes())}`;
}

function tomorrow() {
  const date = new Date();
  date.setDate(date.getDate() + 1);
  date.setHours(9, 0, 0, 0);
  return date;
}

function parts(entry) {
  const at = reminders.get(entry.id);
  const place = `/api/entries/${entry.id}/reminder`;
  const field = element("input", { type: "datetime-local", required: "", value: local(at ? new Date(at) : tomorrow()) });
  const save = (event) => {
    event.preventDefault();
    run(() => call("PUT", place, { at: new Date(field.value).getTime() }));
  };
  const remove = element("button", { type: "button", class: "quiet", onclick: () => run(() => call("DELETE", place)) }, "Nicht erinnern");
  const title = at ? `Erinnerung: ${new Date(at).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" })}` : "Erinnern";
  return [
    element(
      "details",
      {},
      element("summary", { "aria-label": `${title}, ${entry.title}` }, title),
      element(
        "form",
        { onsubmit: save },
        element("label", { class: "field" }, "Wann?", field),
        element("div", {}, element("button", {}, "Speichern"), ...(at ? [remove] : [])),
      ),
    ),
  ];
}

extendRows({
  async load() {
    reminders = new Map((await call("GET", "/api/reminders")).map(({ entry, at }) => [entry, at]));
  },
  parts,
});
