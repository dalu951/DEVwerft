// „Etwas stimmt nicht“: schickt eine Meldung an den, der die App betreibt.
import { call } from "./api.js";

const get = (id) => document.getElementById(id);

/** Nur der Weg zur Seite, ohne Angaben hinter `?` und ohne Codes aus Links. */
function page() {
  return location.pathname + (/^#\/[\w/-]*$/.test(location.hash) ? location.hash : "");
}

/** Den Knopf gibt es nur, wo Meldungen auch jemand abholt. */
export async function showReport() {
  get("report-card").hidden = !(await call("GET", "/api/reports/open")).open;
  get("report-page").textContent = page();
  get("report").reset();
  for (const id of ["report-error", "report-done"]) get(id).textContent = "";
}

get("report-card").addEventListener("toggle", () => {
  get("report-page").textContent = page();
});

get("report").addEventListener("submit", async (event) => {
  event.preventDefault();
  const form = event.currentTarget;
  const button = form.querySelector("button");
  for (const id of ["report-error", "report-done"]) get(id).textContent = "";
  button.disabled = true;
  try {
    await call("POST", "/api/reports", { text: form.elements.text.value, page: page() });
    form.reset();
    get("report-done").textContent = "Danke, die Meldung ist gespeichert.";
  } catch (error) {
    get("report-error").textContent = error.message;
    if (error.status === 401) document.dispatchEvent(new Event("signed-out"));
  } finally {
    button.disabled = false;
  }
});
