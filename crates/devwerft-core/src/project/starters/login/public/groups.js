// Gruppen: auswählen, wessen Einträge zu sehen sind, einladen, Mitglieder verwalten.
import { call, element } from "./api.js";
import { showEntries, showOnly } from "./entries.js";
import { showLink } from "./links.js";
import { closeTable } from "./transfer.js";

const get = (id) => document.getElementById(id);
const choice = get("group");
let groups = [];
let me = null;

const current = () => groups.find((group) => group.id === choice.value) ?? groups[0];

async function run(work) {
  get("group-message").textContent = "";
  try {
    await work();
  } catch (error) {
    get("group-message").textContent = error.message;
    if (error.status === 401) document.dispatchEvent(new Event("signed-out"));
    // Die Gruppe gibt es für diesen Nutzer nicht mehr.
    if (error.status === 404) await showGroups(me).catch(() => {});
  }
}

/** Lädt alles neu und zeigt `wanted`, sonst die bisherige Gruppe. */
export async function showGroups(user, wanted = choice.value) {
  me = user;
  groups = await call("GET", "/api/groups");
  choice.replaceChildren(...groups.map((group) => element("option", { value: group.id }, group.name)));
  choice.value = groups.some((group) => group.id === wanted) ? wanted : groups[0].id;
  await showGroup();
}

async function showGroup() {
  const group = current();
  const manages = group.role === "owner";
  get("add-group").value = group.id;
  get("group-hint").textContent = group.personal
    ? "Diese Einträge siehst nur du."
    : "Alle in dieser Gruppe sehen und ändern dieselben Einträge.";
  get("group-details").hidden = group.personal;
  for (const id of ["invite", "revoke"]) get(id).hidden = !manages;
  get("invite-link").replaceChildren();
  get("members").replaceChildren(...group.members.map((member) => row(group, member, manages)));
  closeTable();
  showOnly((entry) => entry.group === group.id);
  await showEntries();
}

function row(group, member, manages) {
  const self = member.id === me.id;
  const remove = () =>
    run(async () => {
      await call("DELETE", `/api/groups/${group.id}/members/${member.id}`);
      await showGroups(me);
    });
  // Ein zweiter Klick bestätigt, damit niemand aus Versehen draußen ist.
  const button = element("button", { type: "button", class: "quiet" }, self ? "Verlassen" : "Entfernen");
  button.setAttribute("aria-label", self ? "Gruppe verlassen" : `${member.email} entfernen`);
  button.addEventListener("click", () => {
    if (button.dataset.sure) return remove();
    button.dataset.sure = "yes";
    const alone = self && group.members.length === 1;
    button.textContent = alone ? "Wirklich? Damit verschwinden alle Einträge der Gruppe" : "Wirklich?";
    button.setAttribute("aria-label", `${button.textContent} ${self ? "Gruppe verlassen" : `${member.email} entfernen`}`);
  });
  const role = member.role === "owner" ? [element("small", {}, "Verwaltet die Gruppe")] : [];
  return element("li", {}, element("span", {}, self ? `${member.email} (du)` : member.email, ...role), ...(self || manages ? [button] : []));
}

choice.addEventListener("change", () => run(showGroup));
get("new-group").addEventListener("submit", (event) => {
  event.preventDefault();
  const form = event.target;
  run(async () => {
    const group = await call("POST", "/api/groups", Object.fromEntries(new FormData(form)));
    form.reset();
    form.closest("details").open = false;
    await showGroups(me, group.id);
    choice.focus();
  });
});
get("invite").addEventListener("click", () =>
  run(async () => {
    const link = await call("POST", `/api/groups/${current().id}/invitation`);
    showLink(get("invite-link"), { kind: "invite", ...link, text: `Einladung zu „${current().name}“. Ein früherer Link gilt nicht mehr.` });
  }),
);
get("revoke").addEventListener("click", () =>
  run(async () => {
    await call("DELETE", `/api/groups/${current().id}/invitation`);
    get("invite-link").replaceChildren(element("p", { class: "muted", role: "status" }, "Mit einem früheren Link kommt niemand mehr herein."));
  }),
);
