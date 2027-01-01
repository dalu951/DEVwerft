// Gruppen: auswählen, wessen Einträge zu sehen sind, einladen, Mitglieder verwalten.
import { call, element } from "./api.js";
import { showEntries, showOnly } from "./entries.js";
import { showLink } from "./links.js";
import { closeTable } from "./transfer.js";

const get = (id) => document.getElementById(id);
const choice = get("group");
let groups = [];
let me = null;

const ROLES = { owner: "Darf verwalten", member: "Darf eintragen", reader: "Darf nur lesen" };

const current = () => groups.find((group) => group.id === choice.value) ?? groups[0];

async function run(work) {
  get("group-message").textContent = "";
  try {
    await work();
  } catch (error) {
    get("group-message").textContent = error.message;
    if (error.status === 401) document.dispatchEvent(new Event("signed-out"));
    // Die Gruppe gibt es für diesen Nutzer nicht mehr.
    // Oder er darf dort inzwischen weniger.
    if ([403, 404, 409].includes(error.status)) await showGroups(me).catch(() => {});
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
  const readOnly = group.role === "reader";
  get("add-group").value = group.id;
  get("group-hint").textContent = group.personal
    ? "Diese Einträge siehst nur du."
    : readOnly
      ? "Du liest hier mit. Ändern kannst du in dieser Gruppe nichts."
      : "Alle in dieser Gruppe sehen dieselben Einträge.";
  for (const id of ["new-entry", "table-load"]) get(id).hidden = readOnly;
  get("empty").textContent = readOnly ? "Noch nichts da." : "Noch nichts da. Füge oben den ersten Eintrag hinzu.";
  get("group-details").hidden = group.personal;
  for (const id of ["invite", "revoke", "invite-role-field"]) get(id).hidden = !manages;
  get("invite-link").replaceChildren();
  get("members").replaceChildren(...group.members.map((member) => row(group, member, manages)));
  closeTable();
  showOnly((entry) => entry.group === group.id, { readOnly });
  await showEntries();
}

function row(group, member, manages) {
  const self = member.id === me.id;
  const remove = () =>
    run(async () => {
      await call("DELETE", `/api/groups/${group.id}/members/${member.id}`);
      await showGroups(me);
    });
  const alone = self && group.members.length === 1;
  const last = self && manages && !group.members.some((other) => other !== member && other.role === "owner");
  let sure = "Wirklich?";
  if (alone) sure = "Wirklich? Damit verschwinden alle Einträge der Gruppe";
  else if (last) sure = "Wirklich? Dann verwaltet jemand anderes die Gruppe";
  const label = self ? "Gruppe verlassen" : `${member.email} entfernen`;
  const button = confirmed({ text: self ? "Verlassen" : "Entfernen", label, sure }, remove);
  const name = self ? `${member.email} (du)` : member.email;
  return element(
    "li",
    { class: "member" },
    element("span", {}, name, ...(manages ? [] : [element("small", {}, ROLES[member.role])])),
    ...(manages ? [rights(group, member)] : []),
    ...(self || manages ? [button] : []),
  );
}

/** Auswahl, was jemand in der Gruppe darf. Gilt sofort. */
function rights(group, member) {
  const choose = (event) =>
    run(async () => {
      const role = event.target.value;
      await call("PUT", `/api/groups/${group.id}/members/${member.id}`, { role });
      await showGroups(me);
      get("members").querySelector(`[data-member="${member.id}"]`)?.focus();
    });
  const options = Object.entries(ROLES).map(([value, text]) => element("option", { value }, text));
  const select = element("select", { "aria-label": `Rechte von ${member.email}`, "data-member": member.id, onchange: choose }, ...options);
  select.value = member.role;
  return select;
}

/** Ein Knopf, den erst ein zweiter Klick auslöst, damit niemand aus Versehen draußen ist. */
export function confirmed({ text, label, sure = "Wirklich?", ...more }, work) {
  const button = element("button", { type: "button", class: "quiet", "aria-label": label, ...more }, text);
  button.addEventListener("click", () => {
    if (button.dataset.sure) return work();
    button.dataset.sure = "yes";
    button.textContent = sure;
    button.setAttribute("aria-label", `${sure} ${label}`);
  });
  return button;
}

document.addEventListener("rights-changed", () => showGroups(me).catch(() => {}));
choice.addEventListener("change", () => {
  get("message").textContent = "";
  run(showGroup);
});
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
    const role = get("invite-role").value;
    const link = await call("POST", `/api/groups/${current().id}/invitation`, { role });
    const may = role === "reader" ? "nur lesen" : "eintragen";
    showLink(get("invite-link"), { kind: "invite", ...link, text: `Einladung zu „${current().name}“, wer kommt, darf ${may}. Ein früherer Link gilt nicht mehr.` });
  }),
);
get("revoke").addEventListener("click", () =>
  run(async () => {
    await call("DELETE", `/api/groups/${current().id}/invitation`);
    get("invite-link").replaceChildren(element("p", { class: "muted", role: "status" }, "Mit einem früheren Link kommt niemand mehr herein."));
  }),
);
