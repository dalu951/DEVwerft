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
import net from "node:net";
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
const MAX_ANSWER = 4 * 1024 * 1024;
const MAX_ENV_BYTES = 64 * 1024;
const SMTP_PORTS = new Set([25, 465, 587, 2525]);
const SMTP_KEYS = new Set(["SMTP_HOST", "SMTP_PORT", "SMTP_USER", "SMTP_PASSWORD", "MAIL_FROM", "MAIL_LIMIT"]);
const SAFE_NAME = /^[A-Za-z0-9][A-Za-z0-9_-]*$/;

const fresh = () => ({ seen: 0, container: null, crashes: 0, misses: 0, since: 0, calm: 0, open: false, post: null, mailed: 0, mailbox: false, events: [] });

/**
 * Was folgt daraus? Ändert den Stand und sagt, ob ein Neustart dran ist. `seen` fehlt, wenn es
 * gerade keinen Container gibt, dann ist das Produkt offline genommen.
 */
export function judge(state, seen, now) {
  if (state.container !== (seen?.id ?? null)) {
    // Eine neue Fassung oder gar keine: Was offen war, hat sich damit erledigt.
    const last = state.events.at(-1);
    if (state.open && last) Object.assign(last, { until: now, mail: last.mail ?? "off" });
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
      const prev = state.events.at(-1);
      if (prev) prev.mail = "muted";
      state.post = null;
    }
    state.events.push({ kind: crashed ? "crash" : "silent", at: crashed ? now : state.since, until: null, restarted: null, mail: null });
    if (state.events.length > EVENTS) state.events.splice(0, state.events.length - EVENTS);
    Object.assign(state, { open: true, calm: 0 });
  }
  const event = state.events.at(-1);
  if (!event) return false;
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
    let settled = false;
    const fail = (error) => {
      if (settled) return;
      settled = true;
      reject(error);
    };
    const request = http.request({ agent: false, timeout: 40_000, ...options }, (response) => {
      let text = "";
      let bytes = 0;
      if (!wanted) {
        response.destroy();
        if (!settled) {
          settled = true;
          resolve(response.statusCode);
        }
        return;
      }
      response.setEncoding("utf8");
      response.on("data", (chunk) => {
        bytes += Buffer.byteLength(chunk);
        if (bytes > MAX_ANSWER) {
          request.destroy(new Error("Antwort von Docker ist zu groß"));
          return;
        }
        text += chunk;
      });
      response.on("error", fail);
      response.on("end", () => {
        if (settled) return;
        settled = true;
        if (response.statusCode >= 300) return reject(new Error(`Docker antwortet mit ${response.statusCode}`));
        try {
          resolve(text ? JSON.parse(text) : null);
        } catch (error) {
          reject(error);
        }
      });
    });
    request.on("timeout", () => request.destroy(new Error("keine Antwort")));
    request.on("error", fail);
    request.end();
  });
}

/** Der Container des Produkts, wie Docker ihn beschreibt, oder `null`. */
async function find(docker, name) {
  const label = [`com.docker.compose.project=${name}`, "com.docker.compose.service=app"];
  const all = await ask({ ...docker, path: `/containers/json?all=1&filters=${encodeURIComponent(JSON.stringify({ label }))}` }, true);
  return Array.isArray(all) && all.length ? ask({ ...docker, path: `/containers/${all[0].Id}/json` }, true) : null;
}

async function look({ docker, port }, name, order) {
  const found = await find(docker, name);
  if (!found) return null;
  const host = found.State.Running && found.NetworkSettings.Networks["devwerft-web"]?.IPAddress;
  const headers = { host: new URL(order.url).host };
  const code = host ? await ask({ host, port, path: "/", headers, timeout: 10_000 }, false).catch(() => 0) : 0;
  return { id: found.Id, crashes: found.RestartCount, answers: code >= 200 && code < 400 };
}

/** Liest ausschließlich SMTP-Angaben aus einer hostseitigen .env-Datei. */
function parseEnvFile(text) {
  const out = Object.create(null);
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const eq = line.indexOf("=");
    if (eq <= 0) continue;
    const key = line.slice(0, eq).trim();
    if (!SMTP_KEYS.has(key)) continue;
    let value = line.slice(eq + 1).trim();
    if (value.startsWith("'") && value.endsWith("'") && value.length >= 2) {
      value = value.slice(1, -1);
    } else if (value.startsWith('"') && value.endsWith('"') && value.length >= 2) {
      value = value.slice(1, -1).replace(/\\(["\\$])/g, "$1");
    } else {
      const comment = value.indexOf(" #");
      if (comment >= 0) value = value.slice(0, comment).trim();
    }
    out[key] = value;
  }
  return out;
}

function isBlockedIpv4(a, b) {
  return a === 127 || a === 0 || (a === 169 && b === 254);
}

/** Prüft, ob SMTP_HOST auf Loopback, Link-Local oder eine IPv4-Kurzschreibweise zeigt. */
function isAllowedSmtpHost(rawHost, allowLocal) {
  const host = rawHost.trim().toLowerCase().replace(/^\[(.*)\]$/, "$1");
  if (!host || /[\s\0-\x1f\x7f%]/.test(host)) return false;
  if (allowLocal) return true;
  if (host === "localhost" || host === "localhost.localdomain" || host.endsWith(".localhost")) return false;
  const family = net.isIP(host);
  if (family === 4) {
    const [a, b] = host.split(".").map(Number);
    return !isBlockedIpv4(a, b);
  }
  if (family === 6) {
    let norm;
    try {
      norm = new URL(`http://[${host}]`).hostname.slice(1, -1).toLowerCase();
    } catch {
      return false;
    }
    if (norm === "::" || norm === "::1" || /^fe[89ab][0-9a-f]?:/i.test(norm)) return false;
    const mapped = /^::(?:ffff:)?([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(norm);
    if (mapped) {
      const hi = parseInt(mapped[1], 16);
      const lo = parseInt(mapped[2], 16);
      return !isBlockedIpv4(hi >> 8, hi & 255) && !(hi === 0 && lo === 1);
    }
    return true;
  }
  // Verkürzte, dezimale oder hexadezimale IPv4-Formen (z. B. 127.1, 2130706433, 0x7f000001) ablehnen.
  if (host.split(".").every((label) => /^(?:0x[0-9a-f]+|\d+)$/i.test(label))) return false;
  return /^[a-z0-9.-]+$/.test(host) && !host.startsWith(".") && !host.endsWith(".");
}

function readProductMail(appsDir, name, publicUrl, allowLocal) {
  if (!SAFE_NAME.test(name)) return { mail: null, key: "invalid" };
  const file = join(appsDir, name, ".env");
  let stat;
  try {
    stat = fs.statSync(file);
  } catch {
    return { mail: null, key: "missing" };
  }
  if (!stat.isFile() || stat.size > MAX_ENV_BYTES) {
    console.error(`${name}: Die .env-Datei ist zu groß oder keine reguläre Datei.`);
    return { mail: null, key: `bad:${stat.mtimeMs}:${stat.size}` };
  }
  const key = `${stat.mtimeMs}:${stat.size}`;
  let env;
  try {
    env = parseEnvFile(fs.readFileSync(file, "utf8"));
  } catch {
    return { mail: null, key };
  }
  if (!env.SMTP_HOST) return { mail: null, key };
  if (!isAllowedSmtpHost(env.SMTP_HOST, allowLocal)) {
    console.error(`${name}: SMTP_HOST wird abgelehnt (Loopback/Link-Local oder ungültig).`);
    return { mail: null, key };
  }
  const port = Number(env.SMTP_PORT || 465);
  if (!allowLocal && !SMTP_PORTS.has(port)) {
    console.error(`${name}: SMTP_PORT wird abgelehnt (erlaubt: 25, 465, 587, 2525).`);
    return { mail: null, key };
  }
  return { mail: readMail(env, publicUrl), key };
}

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
  if (!event) {
    state.post = null;
    return;
  }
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
  fs.readdirSync(join(dir, "produkte")).flatMap((file) => {
    if (!file.endsWith(".json")) return [];
    const name = file.slice(0, -5);
    return SAFE_NAME.test(name) ? [name] : [];
  });

/** Gibt die Funktion zurück, die einmal nach allen Produkten sieht. */
export function watch(options = {}) {
  const place = {
    dir: "/wache",
    appsDir: "/apps",
    docker: { socketPath: "/var/run/docker.sock" },
    port: 3000,
    allowLocalSmtp: false,
    locked,
    clock: () => Math.floor(Date.now() / 1000),
    ...options,
  };
  const known = new Map();

  function recall(name, now) {
    let state = fresh();
    try {
      const parsed = read(join(place.dir, "stand", `${name}.json`));
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) state = { ...state, ...parsed };
    } catch (error) {
      if (error.code !== "ENOENT") console.error(`${name}: Der Stand war nicht lesbar, der Verlauf beginnt neu.`);
    }
    if (!Array.isArray(state.events)) state.events = [];
    if (state.events.length > EVENTS) state.events.splice(0, state.events.length - EVENTS);
    if (!state.events.length) {
      state.open = false;
      state.post = null;
    }
    if (state.seen && now - state.seen > 2 * BEAT * TICK) {
      // Eine Störung, um die es noch geht, bleibt die letzte in der Liste.
      state.events.splice(state.open || state.post ? -1 : state.events.length, 0, { kind: "gap", at: state.seen, until: now });
      if (state.events.length > EVENTS) state.events.splice(0, state.events.length - EVENTS);
    }
    return { state, mail: null, mailKey: null, saved: "" };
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
        const event = state.events.at(-1);
        if (!event) return;
        event.restarted = now;
        save();
        await ask({ ...place.docker, method: "POST", path: `/containers/${seen.id}/restart?t=20` }, true).catch((error) => console.error(`${name}: Neustart gescheitert, ${error.message}`));
      });
      if (!free) return;
    }
    if (seen) {
      const next = readProductMail(place.appsDir, name, order.url, place.allowLocalSmtp);
      if (entry.mailKey !== next.key || entry.mailFor !== seen.id) {
        entry.mail = next.mail;
        entry.mailKey = next.key;
        entry.mailFor = seen.id;
        state.mailbox = !!entry.mail;
      }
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
export async function probe(
  name,
  { dir = "/wache", appsDir = "/apps", docker = { socketPath: "/var/run/docker.sock" }, allowLocalSmtp = false } = {},
) {
  if (!SAFE_NAME.test(String(name ?? ""))) return { result: "no-product" };
  const order = read(join(dir, "produkte", `${name}.json`));
  const found = await find(docker, name);
  if (!found) return { result: "no-product" };
  const { mail } = readProductMail(appsDir, name, order.url, allowLocalSmtp);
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

/** Erlaubt lokales SMTP nur bei expliziter Freigabe durch den Server-Admin (Datei oder Umgebung). */
export function localSmtpAllowed(dir = "/wache") {
  return process.env.DW_ALLOW_LOCAL_SMTP === "1" || fs.existsSync(join(dir, "erlaube-lokales-smtp"));
}

if (process.argv[2] === "probe") {
  console.log(JSON.stringify(await probe(process.argv[3], { allowLocalSmtp: localSmtpAllowed() })));
} else if (process.argv[2] === "los") {
  for (const signal of ["SIGTERM", "SIGINT"]) process.on(signal, () => process.exit(0));
  const round = watch({ allowLocalSmtp: localSmtpAllowed() });
  for (;;) {
    await round();
    await new Promise((resolve) => setTimeout(resolve, TICK * 1000));
  }
}
