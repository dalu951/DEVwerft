// Zeigt entweder die Anmeldung oder die eigenen Einträge.
import { call, element } from "./api.js";
import "./files.js";
import { confirmed, showGroups } from "./groups.js";
import { showLink, takeCode } from "./links.js";
import { openMailLink, showMessages } from "./messages.js";
import "./reminders.js";
import { showReport } from "./report.js";
import { closeTable } from "./transfer.js";

const get = (id) => document.getElementById(id);
const enter = get("enter");
let creating = false;
/** Darf sich hier jeder ohne Einladung ein Konto anlegen? */
let open = false;
/** Eine geöffnete Einladung: `{ code, group }`. */
let invitation = null;
let resetCode = null;

function mode(create) {
  creating = create;
  get("switch").hidden = !create && !open && !invitation;
  const invited = invitation?.group ? `Du bist zu „${invitation.group}“ eingeladen. Leg ein Konto an oder melde dich an. Die anderen dort sehen dann deine E-Mail-Adresse.` : "";
  const closed = open || invitation ? "" : "Neue Konten gibt es hier nur mit einem Einladungslink.";
  get("welcome-hint").textContent = invited || closed;
  get("welcome-hint").hidden = !(invited || closed);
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

/** Zählt mit, damit ein überholtes Laden nichts mehr einblendet. */
let shown = 0;

/** Zeigt die Anmeldung oder die Einträge, auf Wunsch die der Gruppe `wanted`. */
async function show(user, wanted) {
  const turn = ++shown;
  const inside = Boolean(user) && !resetCode;
  const reveal = (visible) => {
    for (const id of ["home", "logout", "who"]) get(id).hidden = !visible;
  };
  get("reset").hidden = !resetCode;
  get("welcome").hidden = Boolean(user) || Boolean(resetCode);
  if (!inside) reveal(false);
  get("who").textContent = user?.email ?? "";
  // Nichts vom vorigen Nutzer stehen lassen.
  for (const id of ["entries", "members", "invite-link", "accounts", "reset-link", "messages"]) get(id).replaceChildren();
  for (const id of ["message", "group-message", "account-message", "account-done"]) get(id).textContent = "";
  closeTable();
  get("operator").hidden = !user?.admin;
  get("invited").hidden = !user || !invitation?.group;
  get("invited-title").textContent = `Einladung zu „${invitation?.group}“`;
  if (!user) return mode(creating || Boolean(invitation));
  try {
    if (user.admin) await showAccounts(user);
    await showGroups(user, wanted);
    await showMessages();
    await showReport();
  } finally {
    // Erst jetzt, sonst rutscht beim Laden alles nach unten und ein Klick geht daneben.
    if (inside && turn === shown) reveal(true);
  }
}

/** Wer die App betreibt, hilft bei vergessenen Passwörtern und sperrt Konten. */
async function showAccounts(me) {
  const others = (await call("GET", "/api/accounts")).filter((account) => account.id !== me.id);
  get("operator").hidden = others.length === 0;
  get("accounts").replaceChildren(
    ...others.map(({ id, email, blocked }) => {
      const run = async (work) => {
        get("account-message").textContent = "";
        try {
          await work();
        } catch (error) {
          get("account-message").textContent = error.message;
        }
      };
      const offer = () =>
        run(async () => {
          const link = await call("POST", `/api/accounts/${id}/reset`);
          showLink(get("reset-link"), { kind: "reset", ...link, text: `Neues Passwort für ${email}` });
        });
      const block = (address) => () =>
        run(async () => {
          await call("POST", `/api/accounts/${id}/${address}`);
          get("reset-link").replaceChildren();
          // Auch die Gruppen können sich dadurch ändern.
          await showGroups(me);
          await showAccounts(me);
          get("accounts").querySelector(`[data-account="${id}"]`)?.focus();
        });
      const buttons = blocked
        ? [element("button", { type: "button", class: "quiet", "data-account": id, "aria-label": `${email} freigeben`, onclick: block("unblock") }, "Freigeben")]
        : [
            element("button", { type: "button", class: "quiet", "aria-label": `Link für ${email}`, onclick: offer }, "Link erstellen"),
            confirmed({ text: "Sperren", label: `${email} sperren`, "data-account": id }, block("block")),
          ];
      return element("li", {}, element("span", {}, email, ...(blocked ? [element("small", {}, "Gesperrt")] : [])), ...buttons);
    }),
  );
}

/** Löst die offene Einladung ein und zeigt die neue Gruppe. */
async function join(user) {
  const { group } = await call("POST", "/api/join", { code: invitation.code });
  invitation = null;
  await show(user, group);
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
  const invited = creating && invitation ? { invitation: invitation.code } : {};
  const { user } = await call("POST", creating ? "/api/register" : "/api/login", { ...data, ...invited });
  // Mit dem ersten Konto ist die Anmeldung zu.
  open = (await call("GET", "/api/me")).open;
  // Ein neues Konto ist schon dabei. Ein vorhandenes fragt die Seite, ob es beitreten will.
  const joined = creating && invitation?.group;
  if (creating) invitation = null;
  creating = false;
  const group = joined ? (await call("GET", "/api/groups")).find((one) => !one.personal)?.id : undefined;
  await show(user, group);
});
onSubmit(get("renew"), get("reset-message"), async (data) => {
  const { user } = await call("POST", "/api/reset", { code: resetCode, ...data });
  resetCode = null;
  await show(user);
});
onSubmit(get("change"), get("account-message"), async (data) => {
  await call("POST", "/api/password", data);
  get("account-done").textContent = "Das Passwort ist geändert. Andere Geräte sind abgemeldet.";
});
onSubmit(get("remove"), get("account-message"), async (data) => {
  await call("DELETE", "/api/me", { ...data, entries: data.entries === "on" });
  open = (await call("GET", "/api/me")).open;
  await show(null);
});
get("switch").addEventListener("click", () => mode(!creating));
get("logout").addEventListener("click", async () => {
  await call("POST", "/api/logout").catch(() => {});
  await show(null);
});
get("join").addEventListener("click", async () => {
  try {
    await join((await call("GET", "/api/me")).user);
  } catch (error) {
    get("invited").hidden = true;
    get("group-message").textContent = error.message;
  }
});
get("decline").addEventListener("click", () => {
  invitation = null;
  get("invited").hidden = true;
});
get("reset-cancel").addEventListener("click", () => {
  resetCode = null;
  start();
});
document.addEventListener("signed-out", () => show(null));
// Ein Link kann auch in einem schon offenen Fenster landen.
window.addEventListener("hashchange", () => start());

async function start() {
  let problem = "";
  try {
    const link = takeCode();
    if (link?.kind === "reset") resetCode = link.code;
    if (link?.kind === "mail" || link?.kind === "stop") openMailLink(link);
    if (link?.kind === "invite") {
      try {
        invitation = { code: link.code, ...(await call("POST", "/api/invitation", { code: link.code })) };
      } catch (error) {
        problem = error.message;
      }
    }
    const answer = await call("GET", "/api/me");
    open = answer.open;
    await show(answer.user);
    if (problem) get(answer.user ? "group-message" : "welcome-message").textContent = problem;
  } catch (error) {
    await show(null);
    get("welcome-message").textContent = error.message;
  }
}

await start();
