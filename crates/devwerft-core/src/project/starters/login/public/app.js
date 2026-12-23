// Zeigt entweder die Anmeldung oder die eigenen Einträge.
import { call } from "./api.js";
import { showEntries } from "./entries.js";

const get = (id) => document.getElementById(id);
const enter = get("enter");
let creating = false;

function mode(create) {
  creating = create;
  get("welcome-title").textContent = create ? "Neues Konto" : "Anmelden";
  get("submit").textContent = create ? "Konto anlegen" : "Anmelden";
  get("switch").textContent = create ? "Ich habe schon ein Konto" : "Neues Konto anlegen";
  get("welcome-message").textContent = "";
  get("rule").hidden = !create;
  const password = enter.elements.password;
  password.autocomplete = create ? "new-password" : "current-password";
  if (create) password.minLength = 10;
  else password.removeAttribute("minlength");
}

async function show(user) {
  get("welcome").hidden = Boolean(user);
  for (const id of ["home", "logout", "who"]) get(id).hidden = !user;
  get("who").textContent = user?.email ?? "";
  // Nichts vom vorigen Nutzer stehen lassen.
  get("entries").replaceChildren();
  if (user) await showEntries();
}

/** Schickt ein Formular ab und zeigt Fehler dort, wo sie hingehören. */
function onSubmit(form, message, work) {
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    message.textContent = "";
    try {
      await work(Object.fromEntries(new FormData(form)));
      form.reset();
    } catch (error) {
      message.textContent = error.message;
    }
  });
}

onSubmit(enter, get("welcome-message"), async (data) => {
  const { user } = await call("POST", creating ? "/api/register" : "/api/login", data);
  await show(user);
});
onSubmit(get("change"), get("account-message"), async (data) => {
  await call("POST", "/api/password", data);
  get("account-done").textContent = "Das Passwort ist geändert. Andere Geräte sind abgemeldet.";
});
onSubmit(get("remove"), get("account-message"), async (data) => {
  await call("DELETE", "/api/me", data);
  await show(null);
});
get("switch").addEventListener("click", () => mode(!creating));
get("logout").addEventListener("click", async () => {
  await call("POST", "/api/logout").catch(() => {});
  await show(null);
});
document.addEventListener("signed-out", () => show(null));

try {
  const { user } = await call("GET", "/api/me");
  await show(user);
} catch (error) {
  await show(null);
  get("welcome-message").textContent = error.message;
}
