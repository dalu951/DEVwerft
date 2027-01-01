// Nachrichten der App und der Schalter für E-Mails.
import { call, element } from "./api.js";

const get = (id) => document.getElementById(id);
const time = (at) => new Date(at).toLocaleString("de-DE", { dateStyle: "medium", timeStyle: "short" });
const WAY = {
  waiting: "E-Mail folgt",
  handed: "E-Mail unterwegs, Ankunft unklar",
  sent: "auch per E-Mail",
  failed: "E-Mail nicht zugestellt",
};
const HINT = {
  off: "Bekomm Erinnerungen auch per E-Mail. Zuerst schickt dir die App einen Link zum Bestätigen.",
  asked: "Öffne den Link in der E-Mail, die gerade unterwegs ist. Sieh auch im Spam-Ordner nach.",
  on: "Du bekommst Erinnerungen auch per E-Mail. Abbestellen kannst du hier oder in jeder E-Mail.",
};
let state = "off";

export async function showMessages() {
  const { mail, operator, messages } = await call("GET", "/api/messages");
  state = mail.state;
  get("messages-card").hidden = messages.length === 0;
  get("messages").replaceChildren(
    ...messages.map(({ subject, body, state: way, created_at: at }) =>
      element(
        "li",
        {},
        element(
          "span",
          {},
          element("strong", {}, subject),
          // Die erste Zeile steht schon im Betreff.
          ...(body.includes("\n\n") ? [element("small", {}, body.slice(body.indexOf("\n\n") + 2))] : []),
          element("small", {}, [time(at), WAY[way]].filter(Boolean).join(", ")),
        ),
      ),
    ),
  );
  get("mail-hint").textContent = mail.available ? HINT[mail.state] : "Hier gehen keine E-Mails hinaus. Erinnerungen siehst du nur in der App.";
  get("mail-switch").hidden = !mail.available && mail.state === "off";
  get("mail-switch").textContent = { off: "E-Mails einschalten", asked: "Doch nicht", on: "E-Mails ausschalten" }[mail.state];
  get("mail-operator").textContent = operator ? about(mail, operator) : "";
}

/** Was nur sieht, wer die App betreibt. */
function about(mail, { sent, limit, problem }) {
  if (!mail.available) return "Du betreibst diese App. Wie du dein Postfach einträgst, steht in der Datei E-MAILS.md.";
  return `Heute gingen ${sent} von höchstens ${limit} E-Mails hinaus.${problem ? ` ${problem} Die App versucht es weiter.` : ""}`;
}

get("mail-switch").addEventListener("click", async () => {
  const button = get("mail-switch");
  get("account-message").textContent = "";
  button.disabled = true;
  try {
    await call(state === "off" ? "POST" : "DELETE", "/api/mail");
    await showMessages();
  } catch (error) {
    get("account-message").textContent = error.message;
    if (error.status === 401) document.dispatchEvent(new Event("signed-out"));
  } finally {
    button.disabled = false;
  }
});

/**
 * Ein Link aus einer E-Mail, das geht auch ohne Anmeldung. Erst der Knopf tut etwas, denn manche
 * Postfächer öffnen Links von selbst, um sie zu prüfen.
 */
export function openMailLink({ kind, code }) {
  const stop = kind === "stop";
  get("mail-link").hidden = false;
  get("mail-link-title").textContent = stop ? "E-Mails abbestellen" : "E-Mails einschalten";
  get("mail-link-text").textContent = stop
    ? "Danach bekommst du von hier keine E-Mails mehr. Dein Konto bleibt."
    : "Danach bekommst du Erinnerungen auch per E-Mail. Abbestellen kannst du in jeder davon.";
  get("mail-link-error").textContent = "";
  const button = get("mail-link-go");
  button.hidden = false;
  button.textContent = stop ? "Keine E-Mails mehr" : "Einschalten";
  button.onclick = async () => {
    get("mail-link-error").textContent = "";
    try {
      await call("POST", stop ? "/api/mail/stop" : "/api/mail/confirm", { code });
      button.hidden = true;
      get("mail-link-text").textContent = stop ? "Erledigt. Du bekommst keine E-Mails mehr." : "Erledigt. Ab jetzt kommen Erinnerungen auch per E-Mail.";
      if (!get("home").hidden) await showMessages();
    } catch (error) {
      get("mail-link-error").textContent = error.message;
    }
  };
}

// Neue Nachrichten erscheinen von selbst, solange die Seite zu sehen ist.
setInterval(() => {
  if (!get("home").hidden && !document.hidden) showMessages().catch(() => {});
}, 60_000);
