// Kleiner Wächter auf dem eigenen Server (ADR-0164). DEVwerft legt dieses Programm nach
// /opt/devwerft/wache und startet es neben den Produkten. Es sieht alle 30 Sekunden nach, startet
// ein Produkt einmal neu, wenn es nicht mehr antwortet, und schreibt je Störung eine E-Mail über
// das Postfach des Produkts. Es nimmt selbst keine Verbindungen an.
//
//   produkte/NAME.json  worauf es aufpasst, schreibt DEVwerft
//   stand/NAME.json     was es gesehen hat, liest DEVwerft beim nächsten Verbinden
//
// mail.mjs ist mail.js aus dem Baustein „Anmeldung“.
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import { join } from "node:path";
import { MailFailure, readMail, sendMail } from "./mail.mjs";

const TICK = 30;
/** So oft hintereinander stumm, dann ist es eine Störung. */
const MISSES = 3;
/** So oft hintereinander gut, dann ist sie vorbei. */
const CALM = 4;
/** Danach hat der Neustart nicht geholfen, in Runden. */
const PATIENCE = 20;
const DAY = 24 * 60 * 60;
/** Nach einem Fehler beim Verschicken, in Runden. */
const MAIL_AGAIN = 20;
/** So oft steht der Stand auch ohne Neues auf der Platte, in Runden. */
const BEAT = 10;
const EVENTS = 50;

const fresh = () => ({ seen: 0, container: null, crashes: 0, misses: 0, since: 0, calm: 0, open: false, post: null, mailed: 0, mailbox: false, events: [] });

/**
 * Was folgt daraus? Ändert den Stand und sagt, ob ein Neustart dran ist. `seen` fehlt, wenn es
 * gerade keinen Container gibt, dann ist das Produkt offline genommen.
 */
export function judge(state, seen, now) {
  if (state.container !== (seen?.id ?? null)) {
    // Eine neue Fassung oder gar keine: Was offen war, hat sich damit erledigt.
    const last = state.events.at(-1);
    if (state.open) Object.assign(last, { until: now, mail: last.mail ?? "off" });
    Object.assign(state, { container: seen?.id ?? null, crashes: seen?.crashes ?? 0, misses: 0, open: false, post: null });
  }
  if (!seen) return false;
  const crashed = seen.crashes > state.crashes;
  state.crashes = seen.crashes;
  if (seen.answers) state.misses = 0;
  else if ((state.misses += 1) === 1) state.since = now;

  if (!state.open) {
    if (!crashed && state.misses < MISSES) return false;
    if (state.post) {
      // Die Nachricht zur vorigen Störung ging noch nicht hinaus, jetzt zählt diese.
      state.events.at(-1).mail = "muted";
      state.post = null;
    }
    state.events.push({ kind: crashed ? "crash" : "silent", at: crashed ? now : state.since, until: null, restarted: null, mail: null });
    state.events.splice(0, state.events.length - EVENTS);
    Object.assign(state, { open: true, calm: 0 });
  }
  const event = state.events.at(-1);
  state.calm = seen.answers && !crashed ? state.calm + 1 : 0;
  if (state.calm >= CALM) {
    event.until = now;
    state.open = false;
    // Einmal am Tag genügt, sonst wird aus einem wackligen Produkt ein volles Postfach.
    if (!state.post && !event.mail) {
      if (now - state.mailed < DAY) event.mail = "muted";
      else state.post = { next: now };
    }
    return false;
  }
  if (!state.post && !event.mail && now - event.at >= PATIENCE * TICK) state.post = { next: now };
  return state.misses >= MISSES && !event.restarted;
}

// ---- Nachsehen ----

function ask(options, wanted) {
  return new Promise((resolve, reject) => {
    const request = http.request({ agent: false, timeout: 40_000, ...options }, (response) => {
      let text = "";
      if (!wanted) {
        response.destroy();
        return resolve(response.statusCode);
      }
      response.setEncoding("utf8");
      response.on("data", (chunk) => (text += chunk));
      response.on("error", reject);
      response.on("end", () => {
        if (response.statusCode >= 300) return reject(new Error(`Docker antwortet mit ${response.statusCode}`));
        resolve(text ? JSON.parse(text) : null);
      });
    });
    request.on("timeout", () => request.destroy(new Error("keine Antwort")));
    request.on("error", reject);
    request.end();
  });
}

/** Der Container des Produkts, wie Docker ihn beschreibt, oder `null`. */
async function find(docker, name) {
  const label = [`com.docker.compose.project=${name}`, "com.docker.compose.service=app"];
  const all = await ask({ ...docker, path: `/containers/json?all=1&filters=${encodeURIComponent(JSON.stringify({ label }))}` }, true);
  return all.length ? ask({ ...docker, path: `/containers/${all[0].Id}/json` }, true) : null;
}

async function look({ docker, port }, name, order) {
  const found = await find(docker, name);
  if (!found) return null;
  const host = found.State.Running && found.NetworkSettings.Networks["devwerft-web"]?.IPAddress;
  const headers = { host: new URL(order.url).host };
  const code = host ? await ask({ host, port, path: "/", headers, timeout: 10_000 }, false).catch(() => 0) : 0;
  return { id: found.Id, crashes: found.RestartCount, answers: code >= 200 && code < 400, env: environment(found) };
}

/** So sieht auch das Produkt seine Angaben, samt dem Postfach aus `.env`. */
const environment = (found) => Object.fromEntries(found.Config.Env.map((line) => [line.slice(0, line.indexOf("=")), line.slice(line.indexOf("=") + 1)]));

/** Hält Übertragungen von DEVwerft auf, solange `work` läuft. `false`, wenn gerade eine läuft. */
async function locked(work) {
  const holder = spawn("flock", ["-n", "/sperre", "sh", "-c", "echo; read _"], { stdio: ["pipe", "pipe", "ignore"] });
  const got = await new Promise((resolve) => {
    holder.stdout.once("data", () => resolve(true));
    holder.once("error", () => resolve(false));
    holder.once("close", () => resolve(false));
  });
  if (!got) return false;
  try {
    await work();
  } finally {
    holder.stdin.end();
  }
  return true;
}

// ---- Bescheid sagen ----

function time(seconds, { language, zone }) {
  const show = (timeZone) =>
    new Date(seconds * 1000).toLocaleString(language === "en" ? "en-US" : "de-DE", { dateStyle: "long", timeStyle: "short", timeZone });
  try {
    return show(zone);
  } catch {
    return `${show("UTC")} UTC`;
  }
}

function letter(order, event) {
  const at = time(event.at, order);
  const back = event.until && time(event.until, order);
  const crash = event.kind === "crash";
  if (order.language === "en") {
    const name = `“${order.title}”`;
    const what = crash ? `Your product ${name} crashed on ${at}.` : `Your product ${name} has not answered since ${at}.`;
    const help = event.restarted ? "The watcher restarted it" : crash ? "It was restarted" : "It came back by itself";
    return {
      subject: !back ? `${name} is down` : crash ? `${name} crashed and is running again` : `${name} did not answer and is running again`,
      lines: back
        ? [crash ? what : `Your product ${name} did not answer from ${at}.`, `${help} and it has been running reliably again since ${back}. You do not need to do anything.`, "Further short outages within 24 hours are only listed in DEVwerft."]
        : [what, event.restarted ? "The watcher restarted it once, which did not help." : "It keeps crashing right after starting.", "Open “My product” in DEVwerft and publish an earlier or repaired version. The entries on your server stay."],
      end: "This message comes from the watcher on your server. You can switch it off in DEVwerft under “Is it still running?”.",
    };
  }
  const name = `„${order.title}“`;
  const what = crash ? `Dein Produkt ${name} ist am ${at} abgestürzt.` : `Dein Produkt ${name} antwortet seit dem ${at} nicht mehr.`;
  const help = event.restarted ? "Der Wächter hat es neu gestartet" : crash ? "Es wurde neu gestartet" : "Es kam von allein wieder";
  return {
    subject: !back ? `${name} ist ausgefallen` : crash ? `${name} war abgestürzt und läuft wieder` : `${name} hat nicht geantwortet und läuft wieder`,
    lines: back
      ? [crash ? what : `Dein Produkt ${name} hat ab dem ${at} nicht geantwortet.`, `${help} und läuft seit dem ${back} wieder zuverlässig. Du musst nichts tun.`, "Weitere kurze Ausfälle innerhalb von 24 Stunden stehen nur in DEVwerft."]
      : [what, event.restarted ? "Der Wächter hat es einmal neu gestartet, das hat nicht geholfen." : "Es stürzt nach dem Start immer wieder ab.", "Öffne in DEVwerft „Mein Produkt“ und veröffentliche eine frühere oder reparierte Fassung. Die Einträge auf deinem Server bleiben."],
    end: "Diese Nachricht kommt vom Wächter auf deinem Server. Ausschalten kannst du ihn in DEVwerft unter „Läuft es noch?“.",
  };
}

const message = (order, { subject, lines, end }) => ({ id: randomUUID(), to: order.to, subject, text: [...lines, order.url, end].join("\n\n") });

/** Höchstens einmal je Störung: Der Stand steht auf der Platte, bevor der Mailserver sie bekommt. */
async function deliver(state, order, mail, now, save) {
  // Während des Verschickens kann nichts dazukommen, es läuft immer nur eine Runde.
  const event = state.events.at(-1);
  const settle = (outcome) => {
    event.mail = outcome;
    state.post = null;
  };
  if (!order.to || !mail) return settle("off");
  if (now - (event.until ?? event.at) > DAY) return settle("failed");
  const claim = () => {
    settle("unclear");
    state.mailed = now;
    save();
    return true;
  };
  try {
    await sendMail(mail, message(order, letter(order, event)), claim);
    event.mail = "sent";
  } catch (error) {
    if (!(error instanceof MailFailure)) throw error;
    if (error.kind === "never") settle("failed");
    else if (error.kind !== "unclear") {
      event.mail = null;
      state.post = { next: now + MAIL_AGAIN * TICK };
    }
  }
}

// ---- Eine Runde ----

const read = (file) => JSON.parse(fs.readFileSync(file, "utf8"));

/** Der Name lässt sich nie als Pfad lesen, er kommt aus dem Verzeichnis selbst. */
const products = (dir) =>
  fs.readdirSync(join(dir, "produkte")).flatMap((file) => (file.endsWith(".json") ? [file.slice(0, -5)] : []));

/** Gibt die Funktion zurück, die einmal nach allen Produkten sieht. */
export function watch(options = {}) {
  const place = { dir: "/wache", docker: { socketPath: "/var/run/docker.sock" }, port: 3000, locked, clock: () => Math.floor(Date.now() / 1000), ...options };
  const known = new Map();

  function recall(name, now) {
    let state = fresh();
    try {
      state = { ...state, ...read(join(place.dir, "stand", `${name}.json`)) };
    } catch (error) {
      if (error.code !== "ENOENT") console.error(`${name}: Der Stand war nicht lesbar, der Verlauf beginnt neu.`);
    }
    if (state.seen && now - state.seen > 2 * BEAT * TICK) {
      // Eine Störung, um die es noch geht, bleibt die letzte in der Liste.
      state.events.splice(state.open || state.post ? -1 : state.events.length, 0, { kind: "gap", at: state.seen, until: now });
    }
    return { state, mail: null, mailFor: null, saved: "" };
  }

  async function visit(name, now) {
    const order = read(join(place.dir, "produkte", `${name}.json`));
    if (!known.has(name)) known.set(name, recall(name, now));
    const entry = known.get(name);
    const { state } = entry;
    const save = () => {
      state.seen = now;
      const file = join(place.dir, "stand", `${name}.json`);
      fs.writeFileSync(`${file}.neu`, JSON.stringify(state));
      fs.renameSync(`${file}.neu`, file);
      entry.saved = JSON.stringify({ ...state, seen: 0 });
    };

    let seen = await look(place, name, order);
    const well = (found) => !found || (found.answers && (found.id !== state.container || found.crashes <= state.crashes));
    if (well(seen)) judge(state, seen, now);
    else {
      // Läuft gerade eine Übertragung, ist eine Pause gewollt.
      const free = await place.locked(async () => {
        seen = await look(place, name, order);
        if (!judge(state, seen, now)) return;
        state.events.at(-1).restarted = now;
        save();
        await ask({ ...place.docker, method: "POST", path: `/containers/${seen.id}/restart?t=20` }, true).catch((error) => console.error(`${name}: Neustart gescheitert, ${error.message}`));
      });
      if (!free) return;
    }
    if (seen && entry.mailFor !== seen.id) {
      entry.mail = readMail(seen.env, order.url);
      entry.mailFor = seen.id;
      state.mailbox = !!entry.mail;
    }
    if (state.post && state.post.next <= now) await deliver(state, order, entry.mail, now, save);
    if (entry.saved !== JSON.stringify({ ...state, seen: 0 }) || now - state.seen >= BEAT * TICK) save();
  }

  return async () => {
    for (const name of products(place.dir)) {
      try {
        await visit(name, place.clock());
      } catch (error) {
        console.error(`${name}: ${error.message}`);
      }
    }
  };
}

/** Schickt auf Wunsch eine Probe und sagt, wie es ausging. */
export async function probe(name, { dir = "/wache", docker = { socketPath: "/var/run/docker.sock" } } = {}) {
  const order = read(join(dir, "produkte", `${name}.json`));
  const found = await find(docker, name);
  if (!found) return { result: "no-product" };
  const mail = readMail(environment(found), order.url);
  if (!mail || !order.to) return { result: "no-mailbox" };
  const text =
    order.language === "en"
      ? { subject: `Test: the watcher for “${order.title}” can reach you`, lines: ["If your product goes down, a message like this one arrives."], end: "This message comes from the watcher on your server." }
      : { subject: `Probe: Der Wächter für „${order.title}“ erreicht dich`, lines: ["Fällt dein Produkt aus, kommt eine Nachricht wie diese."], end: "Diese Nachricht kommt vom Wächter auf deinem Server." };
  try {
    await sendMail(mail, message(order, text), () => true);
    return { result: "sent" };
  } catch (error) {
    if (!(error instanceof MailFailure)) throw error;
    return { result: error.kind, ...(error.code ? { code: error.code } : {}) };
  }
}

if (process.argv[2] === "probe") {
  console.log(JSON.stringify(await probe(process.argv[3])));
} else if (process.argv[2] === "los") {
  for (const signal of ["SIGTERM", "SIGINT"]) process.on(signal, () => process.exit(0));
  const round = watch();
  for (;;) {
    await round();
    await new Promise((resolve) => setTimeout(resolve, TICK * 1000));
  }
}
