// Die Liste der Einträge: hinzufügen, abhaken, löschen.
import { call, element } from "./api.js";

const form = document.getElementById("add");
const list = document.getElementById("entries");
const empty = document.getElementById("empty");
const message = document.getElementById("message");

/** Welche Einträge die Liste zeigt. Ohne Angabe alle, und alle lassen sich ändern. */
let shows = () => true;
let locked = false;
export function showOnly(test, { readOnly = false } = {}) {
  shows = test;
  locked = readOnly;
}

/** Was andere Dateien zu jeder Zeile beitragen: `load` läuft vor der Liste, `parts` je Eintrag. */
const extras = [];
export function extendRows(more) {
  extras.push(more);
}

let entries = [];
/** Was die Liste gerade zeigt. */
export const listed = () => entries;

/** Führt etwas aus und zeigt danach den neuen Stand oder den Fehler. */
export async function run(work) {
  message.textContent = "";
  try {
    await work();
    await showEntries();
  } catch (error) {
    message.textContent = error.message;
    // Gelöscht oder nicht mehr geteilt: Die Liste ist veraltet.
    if (error.status === 404) await showEntries().catch(() => {});
    // Inzwischen darf man hier nur noch lesen oder wieder mehr.
    if (error.status === 403) document.dispatchEvent(new Event("rights-changed"));
    if (error.status === 401) document.dispatchEvent(new Event("signed-out"));
  }
}

export async function showEntries() {
  const [all] = await Promise.all([call("GET", "/api/entries"), ...extras.map((extra) => extra.load())]);
  entries = all.filter(shows);
  empty.hidden = entries.length > 0;
  list.replaceChildren(...entries.map(row));
}

function row(entry) {
  const change = () => run(() => call("PUT", `/api/entries/${entry.id}`, { ...entry, done: !entry.done }));
  return element(
    "li",
    {},
    element(
      "label",
      { class: entry.done ? "done" : "" },
      element("input", { type: "checkbox", checked: entry.done, disabled: locked, onchange: change }),
      element("span", {}, element("strong", {}, entry.title), ...(entry.note ? [element("small", {}, entry.note)] : [])),
    ),
    ...(locked ? [] : [remove(entry)]),
    ...extras.flatMap((extra) => extra.parts(entry, { readOnly: locked })),
  );
}

function remove(entry) {
  const onclick = () => run(() => call("DELETE", `/api/entries/${entry.id}`));
  return element("button", { type: "button", class: "quiet", "aria-label": `${entry.title} löschen`, onclick }, "Löschen");
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  run(async () => {
    await call("POST", "/api/entries", Object.fromEntries(new FormData(form)));
    form.reset();
    form.elements.title.focus();
  });
});
