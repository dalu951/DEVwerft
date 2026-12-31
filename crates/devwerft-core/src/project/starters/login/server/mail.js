// Verschickt eine E-Mail über das Postfach des Betreibers (SMTP). Nur auf dem Server: Ohne
// PUBLIC_URL, also in jeder Vorschau und beim Ausprobieren, gibt es keinen Versand.
import net from "node:net";
import tls from "node:tls";

const PATIENCE = 60_000;
const LOCAL = ["127.0.0.1", "localhost", "::1"];
const ADDRESS = /^[\w.!#$%&'*+/=?^`{|}~-]+@[A-Za-z0-9.-]+$/;

/** Der Zugang aus der Umgebung oder `null`. Er steht nie im Projekt und in keinem Protokoll. */
export function readMail(env, publicUrl) {
  if (!publicUrl || !env.SMTP_HOST) return null;
  const missing = ["SMTP_USER", "SMTP_PASSWORD"].filter((name) => !env[name]);
  const from = env.MAIL_FROM || env.SMTP_USER;
  const port = Number(env.SMTP_PORT || 465);
  const limit = Number(env.MAIL_LIMIT || 100);
  let wrong = missing.length ? `Es fehlt ${missing.join(" und ")}.` : null;
  if (!wrong && !ADDRESS.test(from)) wrong = "MAIL_FROM muss eine E-Mail-Adresse sein.";
  if (!wrong && !(Number.isInteger(port) && port > 0 && port < 65536)) wrong = "SMTP_PORT ist ungültig.";
  if (!wrong && !(Number.isInteger(limit) && limit > 0)) wrong = "MAIL_LIMIT ist ungültig.";
  if (wrong) {
    // Ohne E-Mails läuft alles andere weiter.
    console.error(`Es gehen keine E-Mails hinaus. ${wrong}`);
    return null;
  }
  return { host: env.SMTP_HOST, port, user: env.SMTP_USER, password: env.SMTP_PASSWORD, from, limit, site: publicUrl.replace(/\/+$/, "") };
}

/**
 * Woran es lag. `kind`: "access" betrifft jede E-Mail (Verbindung, Anmeldung), "later" und "never"
 * nur diese, bei "unclear" kann sie angekommen sein. Die Antwort des Mailservers steht nur als
 * Nummer dabei, ihr Text könnte Angaben zum Zugang enthalten.
 */
export class MailFailure extends Error {
  constructor(kind, code = null) {
    super(`E-Mail nicht verschickt (${kind}${code ? `, ${code}` : ""})`);
    this.kind = kind;
    this.code = code;
  }
}

/** Fragt und wartet auf die Antwort, eine nach der anderen. */
class Talk {
  constructor(socket) {
    this.socket = socket;
    this.text = "";
    this.waiting = null;
    this.ended = false;
    this.hear = (chunk) => {
      this.text += chunk.toString("latin1");
      if (this.text.length > 64 * 1024) socket.destroy();
      this.look();
    };
    this.end = () => {
      this.ended = true;
      this.look();
    };
    socket.on("data", this.hear);
    socket.on("error", this.end);
    socket.on("close", this.end);
  }

  look() {
    if (!this.waiting) return;
    const answer = /^(?:\d{3}-.*\r?\n)*(\d{3})(?: .*)?\r?\n/.exec(this.text);
    if (!answer && !this.ended) return;
    const settle = this.waiting;
    this.waiting = null;
    if (answer) this.text = this.text.slice(answer[0].length);
    settle(answer ? { code: Number(answer[1]), text: answer[0] } : { code: 0, text: "" });
  }

  /** `code` ist 0, wenn die Verbindung endet, bevor eine Antwort da ist. */
  ask(line) {
    return new Promise((resolve) => {
      this.waiting = resolve;
      if (line !== null && !this.ended) this.socket.write(`${line}\r\n`);
      this.look();
    });
  }

  leave() {
    this.socket.off("data", this.hear);
  }
}

const base64 = (text) => Buffer.from(text, "utf8").toString("base64");

/** Betreff in kurzen Stücken, die auch Umlaute und Emojis heil lassen. */
function subjectLine(subject) {
  const parts = [""];
  for (const letter of subject.replaceAll(/\p{Cc}+/gu, " ")) {
    if (Buffer.byteLength(parts.at(-1) + letter) > 42) parts.push("");
    parts[parts.length - 1] += letter;
  }
  return parts.map((part) => `=?utf-8?B?${base64(part)}?=`).join("\r\n ");
}

/** Alles steht als Base64 da. So kann kein Text eine Kopfzeile oder das Ende der E-Mail vortäuschen. */
function compose(mail, { id, to, subject, text, stop }) {
  return [
    `From: <${mail.from}>`,
    `To: <${to}>`,
    `Subject: ${subjectLine(subject)}`,
    `Date: ${new Date().toUTCString().replace("GMT", "+0000")}`,
    `Message-ID: <${id}@${new URL(mail.site).hostname}>`,
    "Auto-Submitted: auto-generated",
    ...(stop ? [`List-Unsubscribe: <${stop}>`] : []),
    "MIME-Version: 1.0",
    "Content-Type: text/plain; charset=utf-8",
    "Content-Transfer-Encoding: base64",
    "",
    ...base64(text.replaceAll(/\r?\n/g, "\r\n")).match(/.{1,76}/g),
  ].join("\r\n");
}

/**
 * Verschickt eine E-Mail. `claim` wird genau einmal gefragt, unmittelbar bevor der Mailserver sie
 * bekommt. Was dort festgehalten ist, gilt auch nach einem Absturz. Sagt es `false`, geht nichts
 * hinaus und die Antwort ist `false`. Wirft sonst `MailFailure`.
 */
export async function sendMail(mail, message, claim, signal) {
  if (!ADDRESS.test(message.to)) throw new MailFailure("never");
  const local = LOCAL.includes(mail.host);
  const place = { host: mail.host, port: mail.port, ...(net.isIP(mail.host) ? {} : { servername: mail.host }) };
  let socket = mail.port === 465 ? tls.connect(place) : net.connect(place);
  let handed = false;
  const give = () => socket.destroy();
  // Beim Beenden bricht ab, was noch nicht übergeben ist. Danach zählt nur noch die Antwort.
  const stop = () => handed || give();
  signal?.addEventListener("abort", stop);
  let timer = setTimeout(give, PATIENCE);
  try {
    let talk = new Talk(socket);
    const access = async (line, wanted) => {
      const answer = await talk.ask(line);
      if (answer.code !== wanted) throw new MailFailure("access", answer.code);
      return answer.text;
    };
    const hello = `EHLO ${new URL(mail.site).hostname}`;
    await access(null, 220);
    let offers = await access(hello, 250);
    if (mail.port !== 465 && !(local && !/^250[- ]STARTTLS\b/im.test(offers))) {
      // Ohne Verschlüsselung geht das Passwort nicht auf die Reise.
      await access("STARTTLS", 220);
      talk.leave();
      // Was schon vor der Verschlüsselung ankam, könnte jemand untergeschoben haben.
      if (talk.text) throw new MailFailure("access");
      socket = tls.connect({ ...place, socket });
      talk = new Talk(socket);
      offers = await access(hello, 250);
    }
    if (/^250[- ]AUTH\b.*\bPLAIN\b/im.test(offers)) {
      await access(`AUTH PLAIN ${base64(`\0${mail.user}\0${mail.password}`)}`, 235);
    } else {
      await access("AUTH LOGIN", 334);
      await access(base64(mail.user), 334);
      await access(base64(mail.password), 235);
    }
    await access(`MAIL FROM:<${mail.from}>`, 250);
    const refused = (code) => new MailFailure(!code ? "access" : code >= 500 ? "never" : "later", code);
    const to = await talk.ask(`RCPT TO:<${message.to}>`);
    if (to.code !== 250 && to.code !== 251) throw refused(to.code);
    const data = await talk.ask("DATA");
    if (data.code !== 354) throw refused(data.code);
    if (signal?.aborted || talk.ended) throw new MailFailure("access");
    if (!claim()) return false;
    handed = true;
    clearTimeout(timer);
    timer = setTimeout(give, 2 * PATIENCE);
    const answer = await talk.ask(`${compose(mail, message)}\r\n.`);
    if (!answer.code) throw new MailFailure("unclear");
    if (answer.code >= 300) throw refused(answer.code);
    socket.write("QUIT\r\n");
    return true;
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", stop);
    socket.end();
    setTimeout(give, 1000).unref();
  }
}
