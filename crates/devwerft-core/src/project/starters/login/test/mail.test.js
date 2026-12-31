// Erinnerungen und E-Mails: jede genau einmal, nur mit Zustimmung, nie aus der Vorschau.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { readConfig } from "../server/config.js";
import { visitor, withApp } from "./help.js";
import { openMailbox } from "./mailbox.js";

const PASSWORD = "drei blaue Fahrräder";
const FAST = { every: 20, openSignUp: true };

async function until(done, what) {
  for (let i = 0; i < 500; i += 1) {
    if (await done()) return;
    await sleep(10);
  }
  assert.fail(`Kam nicht: ${what}`);
}
/** Lange genug, dass alles Fällige mehrmals an der Reihe war. */
const settle = () => sleep(200);

async function member(app, name) {
  const ask = visitor(app);
  assert.equal((await ask("POST", "/api/register", { email: `${name}@example.com`, password: PASSWORD })).status, 201);
  return ask;
}

const codeIn = (mail, kind) => new RegExp(`https://verein\\.example/#${kind}=([\\w-]+)`).exec(mail.text)[1];

/** Schaltet E-Mails ein und leert danach das Postfach. */
async function wantMail(app, box, ask) {
  const asked = await ask("POST", "/api/mail");
  assert.equal(asked.status, 200, JSON.stringify(asked.body));
  const code = codeIn(box.inbox.at(-1), "mail");
  assert.equal((await visitor(app)("POST", "/api/mail/confirm", { code })).status, 200);
  box.inbox.length = 0;
}

// Genug Vorlauf, damit der Zeitpunkt auch auf einem ausgelasteten Rechner noch vor uns liegt.
async function remind(ask, entry, after = 400) {
  const { body } = await ask("POST", "/api/entries", entry);
  const place = `/api/entries/${body.id}/reminder`;
  // Auf einem langsamen Rechner ist der Zeitpunkt beim Ankommen manchmal schon vorbei.
  for (let lead = after; ; lead *= 4) {
    const { status } = await ask("PUT", place, { at: Date.now() + lead });
    if (status === 400 && lead < 5000) continue;
    assert.equal(status, 200);
    return place;
  }
}

const states = async (ask) => (await ask("GET", "/api/messages")).body.messages.map((m) => m.state);

function change(app, sql) {
  const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"));
  db.exec(`PRAGMA busy_timeout = 5000; ${sql}`);
  db.close();
}

async function withMailbox(work, config = {}, options = {}) {
  const box = await openMailbox(options);
  try {
    await withApp((app) => work(app, box), { ...FAST, mail: { ...box.access, ...config } });
  } finally {
    await box.close();
  }
}

test("eine Erinnerung kommt bei jedem Mitglied genau einmal an, auch nach einem Neustart", () =>
  withMailbox(async (app, box) => {
    const anna = await member(app, "anna");
    const bert = await member(app, "bert");
    const clara = await member(app, "clara");
    const { body: group } = await anna("POST", "/api/groups", { name: "Verein" });
    const { body: link } = await anna("POST", `/api/groups/${group.id}/invitation`);
    await bert("POST", "/api/join", { code: link.code });
    for (const ask of [anna, bert, clara]) await wantMail(app, box, ask);

    const title = "Morgen ist Training für die Jüngsten 🏐, bitte pünktlich in der großen Halle";
    await remind(anna, { title, note: "Halle 2\n.\nBcc: fremd@example.com", group: group.id });
    await until(() => box.inbox.length === 2, "beide E-Mails");
    await app.restart();
    await settle();
    assert.deepEqual(box.inbox.map((m) => m.to).sort(), ["anna@example.com", "bert@example.com"]);
    const [mail] = box.inbox;
    assert.equal(mail.subject, `Erinnerung: ${title}`);
    assert.ok(mail.text.startsWith(`${title}\r\n\r\nHalle 2\r\n.\r\nBcc: fremd@example.com`), mail.text);
    assert.ok(!/^Bcc:/m.test(mail.head) && mail.head.split("\r\n").every((line) => line.length < 200));
    assert.deepEqual(await states(anna), ["sent"]);
    assert.deepEqual((await anna("GET", "/api/reminders")).body, []);
    // Wer nicht zur Gruppe gehört, erfährt nichts davon.
    assert.deepEqual(await states(clara), []);
  }));

test("endet das Programm mitten im Versand, geht nichts doppelt hinaus und nichts verloren", () => {
  let hang = null;
  return withMailbox(
    async (app, box) => {
      const anna = await member(app, "anna");
      await wantMail(app, box, anna);

      // Vor der Übergabe: Nach dem Neustart kommt sie an.
      hang = "rcpt";
      await remind(anna, { title: "Erste" });
      await until(() => hang === "hing", "der Abbruch");
      await app.restart();
      await until(() => box.inbox.length === 1, "die erste E-Mail");

      // Der Mailserver hat sie, aber seine Antwort geht verloren.
      hang = "end";
      await remind(anna, { title: "Zweite" });
      await until(() => box.inbox.length === 2, "die zweite E-Mail");
      await app.restart();
      await settle();
      assert.deepEqual(box.inbox.map((m) => m.subject), ["Erinnerung: Erste", "Erinnerung: Zweite"]);
      assert.deepEqual((await states(anna)).sort(), ["handed", "sent"]);
    },
    {},
    {
      on(step) {
        if (step !== hang) return undefined;
        hang = "hing";
        return null;
      },
    },
  );
});

test("abgebrochen vom Betriebssystem: der neue Start schickt nur, was noch fehlt", async () => {
  const dir = await mkdtemp(path.join(tmpdir(), "app-test-"));
  const box = await openMailbox();
  let child = null;
  try {
    const main = fileURLToPath(new URL("../server/main.js", import.meta.url));
    const run = async () => {
      const said = [];
      const { access } = box;
      const env = { ...process.env, PORT: "0", HOST: "127.0.0.1", DATA_DIR: dir, PUBLIC_URL: access.site, OPEN_SIGN_UP: "yes" };
      Object.assign(env, { SMTP_HOST: access.host, SMTP_PORT: String(access.port), SMTP_USER: access.user, SMTP_PASSWORD: access.password });
      child = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", main], { env });
      for (const out of [child.stdout, child.stderr]) out.on("data", (text) => said.push(String(text)));
      await until(() => said.join("").includes("Bereit"), "der Start");
      return said;
    };
    await run();
    child.kill("SIGKILL");
    await new Promise((resolve) => child.once("exit", resolve));
    // Zwei fällige Erinnerungen, eine E-Mail war beim Absturz schon übergeben.
    change(
      { dataDir: dir },
      `INSERT INTO users (id, email, password_hash, admin, created_at) VALUES ('u', 'anna@example.com', 'x', 0, '');
       INSERT INTO groups VALUES ('g', 'Verein', 0, '');
       INSERT INTO members VALUES ('g', 'u', 'owner', '');
       INSERT INTO mail_consents VALUES ('u', 'stopp', NULL, 0, 0, 'ja');
       INSERT INTO entries (id, group_id, title, note, done, created_at) VALUES ('e', 'g', 'Fällig', '', 0, ''), ('f', 'g', 'Auch fällig', '', 0, '');
       INSERT INTO reminders VALUES ('e', ${Date.now() - 1000}), ('f', ${Date.now() - 900});
       INSERT INTO messages VALUES ('m', 'u', 'Übergeben', 'Text', 'handed', 0, '${new Date().toISOString()}');`,
    );
    const said = await run();
    await until(() => box.inbox.length === 2, "die fälligen E-Mails");
    await settle();
    assert.deepEqual(box.inbox.map((m) => m.subject), ["Erinnerung: Fällig", "Erinnerung: Auch fällig"]);
    assert.ok(!said.join("").includes(box.access.password));
  } finally {
    child?.kill("SIGKILL");
    await box.close();
    await sleep(100);
    await rm(dir, { recursive: true, force: true, maxRetries: 5 });
  }
});

test("in der Vorschau gibt es keinen Versand, die Nachricht steht in der App", async () => {
  const access = { SMTP_HOST: "mail.example.com", SMTP_USER: "ich@example.com", SMTP_PASSWORD: PASSWORD };
  assert.equal(readConfig(access).mail, null);
  const there = { ...access, PUBLIC_URL: "https://verein.example/" };
  const { mail } = readConfig(there);
  assert.deepEqual([mail.port, mail.limit, mail.from, mail.site], [465, 100, "ich@example.com", "https://verein.example"]);
  // Fehlt etwas, läuft das Produkt ohne E-Mails weiter.
  for (const wrong of [{ SMTP_PASSWORD: "" }, { MAIL_FROM: "a@b.de>\r\nRCPT TO:<c@d.de" }, { MAIL_LIMIT: "viele" }, { SMTP_PORT: "0x" }]) {
    assert.equal(readConfig({ ...there, ...wrong }).mail, null, JSON.stringify(wrong));
  }
  await withApp(async (app) => {
    const anna = await member(app, "anna");
    assert.equal((await anna("POST", "/api/mail")).status, 409);
    await remind(anna, { title: "Blumen gießen" });
    await until(async () => (await states(anna)).length === 1, "die Nachricht");
    assert.deepEqual(await states(anna), ["shown"]);
    assert.equal((await anna("GET", "/api/messages")).body.mail.available, false);
  }, FAST);
});

test("ohne bestätigte Adresse geht keine Erinnerung hinaus, und jede E-Mail lässt sich abbestellen", () =>
  withMailbox(async (app, box) => {
    const anna = await member(app, "anna");
    assert.equal((await anna("POST", "/api/mail")).status, 200);
    assert.equal((await anna("POST", "/api/mail")).status, 429);
    assert.equal((await anna("GET", "/api/messages")).body.mail.state, "asked");
    await remind(anna, { title: "Noch nicht bestätigt" });
    await until(async () => (await states(anna)).length === 1, "die Nachricht");
    await settle();
    assert.equal(box.inbox.length, 1);

    const guest = visitor(app);
    assert.equal((await guest("POST", "/api/mail/confirm", { code: "geraten" })).status, 410);
    const code = codeIn(box.inbox[0], "mail");
    assert.equal((await guest("POST", "/api/mail/confirm", { code })).status, 200);
    assert.equal((await guest("POST", "/api/mail/confirm", { code })).status, 410);
    await remind(anna, { title: "Jetzt" });
    await until(() => box.inbox.length === 2, "die Erinnerung");

    const stop = codeIn(box.inbox[1], "stop");
    assert.ok(box.inbox[1].head.includes(`List-Unsubscribe: <https://verein.example/#stop=${stop}>`));
    assert.equal((await guest("POST", "/api/mail/stop", { code: stop })).status, 200);
    assert.equal((await guest("POST", "/api/mail/stop", { code: stop })).status, 200);
    assert.equal((await anna("GET", "/api/messages")).body.mail.state, "off");
    await remind(anna, { title: "Danach" });
    await until(async () => (await states(anna)).length === 3, "die letzte Nachricht");
    await settle();
    assert.equal(box.inbox.length, 2);
  }));

test("ein gesperrtes Konto bekommt keine E-Mails, nach dem Freigeben kommt, was noch frisch ist", () => {
  let meanwhile = null;
  return withMailbox(
    async (app, box) => {
      const anna = await member(app, "anna");
      const bert = await member(app, "bert");
      const clara = await member(app, "clara");
      const { body: group } = await anna("POST", "/api/groups", { name: "Verein" });
      const { body: link } = await anna("POST", `/api/groups/${group.id}/invitation`);
      for (const ask of [bert, clara]) await ask("POST", "/api/join", { code: link.code });
      for (const ask of [anna, bert]) await wantMail(app, box, ask);
      await clara("POST", "/api/mail");
      const code = codeIn(box.inbox.pop(), "mail");
      const id = async (name) => (await anna("GET", "/api/accounts")).body.find((one) => one.email.startsWith(name)).id;
      const lock = async (name, what) => assert.equal((await anna("POST", `/api/accounts/${await id(name)}/${what}`)).status, 200);
      const waiting = () => {
        const db = new DatabaseSync(path.join(app.dataDir, "app.sqlite"), { readOnly: true });
        const all = db.prepare("SELECT email, subject FROM messages JOIN users ON users.id = user_id WHERE state = 'waiting'").all();
        db.close();
        return all.map((one) => `${one.email} ${one.subject}`);
      };

      await lock("bert", "block");
      await lock("clara", "block");
      // Auch der Link zum Bestätigen gilt für ein gesperrtes Konto nicht.
      assert.equal((await visitor(app)("POST", "/api/mail/confirm", { code })).status, 410);
      await remind(anna, { title: "Training", group: group.id });
      await until(() => box.inbox.length === 1, "Annas E-Mail");
      await app.restart();
      await settle();
      // Für Bert klopft auch niemand beim Mailserver an.
      const before = box.calls;
      await settle();
      assert.equal(box.calls, before);
      assert.deepEqual(box.inbox.map((one) => one.to), ["anna@example.com"]);
      assert.deepEqual(waiting(), ["bert@example.com Erinnerung: Training"]);

      await lock("bert", "unblock");
      await until(() => box.inbox.length === 2, "Berts E-Mail");
      assert.equal(box.inbox[1].to, "bert@example.com");

      // Gesperrt, während die E-Mail schon beim Mailserver angemeldet ist.
      const who = await id("bert");
      meanwhile = () => change(app, `UPDATE users SET blocked = 1 WHERE id = '${who}'`);
      assert.equal((await bert("POST", "/api/login", { email: "bert@example.com", password: PASSWORD })).status, 200);
      await remind(bert, { title: "Zu spät" });
      await until(() => meanwhile === null, "der Versuch");
      await settle();
      assert.equal(box.inbox.length, 2);
      assert.deepEqual(waiting(), ["bert@example.com Erinnerung: Zu spät"]);
    },
    {},
    {
      on(step) {
        if (step === "rcpt" && meanwhile) {
          meanwhile();
          meanwhile = null;
        }
        return undefined;
      },
    },
  );
});

test("mehr als die Obergrenze geht an einem Tag nicht hinaus", () =>
  withMailbox(
    async (app, box) => {
      const anna = await member(app, "anna");
      await wantMail(app, box, anna);
      for (const title of ["eins", "zwei", "drei", "vier"]) await remind(anna, { title });
      await until(async () => (await states(anna)).length === 4, "alle vier Nachrichten");
      await until(() => box.inbox.length === 2, "zwei E-Mails");
      await settle();
      assert.equal(box.inbox.length, 2);
      assert.deepEqual((await states(anna)).sort(), ["sent", "sent", "waiting", "waiting"]);
      const { operator } = (await anna("GET", "/api/messages")).body;
      assert.deepEqual(operator, { limit: 3, sent: 3, problem: null });
      // Am nächsten Tag geht es weiter.
      change(app, "UPDATE _mail_days SET day = '2020-01-01'");
      await until(() => box.inbox.length === 4, "der Rest");
      // Der Anruf zum Bestätigen lässt den Erinnerungen immer etwas übrig.
      const bert = await member(app, "bert");
      assert.equal((await bert("POST", "/api/mail")).status, 429);
    },
    { limit: 3 },
  ));

test("lehnt der Mailserver ab, steht kein Zugang im Protokoll, und niemand klopft ständig an", async () => {
  const said = [];
  let given = null;
  const { error } = console;
  console.error = (...parts) => said.push(parts.map((part) => part?.stack ?? String(part)).join(" "));
  try {
    await withMailbox(
      async (app, box) => {
        given = box.access.password;
        const anna = await member(app, "anna");
        assert.equal((await anna("POST", "/api/mail")).status, 502);
        change(app, "UPDATE mail_consents SET confirmed_at = 'ja'");
        const before = box.calls;
        await remind(anna, { title: "Training" });
        await until(async () => (await states(anna))[0] === "waiting" && box.calls > before, "der Versuch");
        await settle();
        assert.equal(box.calls, before + 1);
        const { body } = await anna("GET", "/api/messages");
        assert.match(body.operator.problem, /Benutzername oder Passwort/);
        assert.ok(!JSON.stringify(body).includes(given));
        // Der Neustart versucht es sofort noch einmal.
        await app.restart();
        await until(() => box.calls > before + 1, "der zweite Versuch");
      },
      {},
      { secret: "ein anderes" },
    );
  } finally {
    console.error = error;
  }
  const text = said.join("\n");
  assert.match(text, /Benutzername oder Passwort/);
  for (const secret of [given, Buffer.from(`\0verein@example.com\0${given}`).toString("base64")]) assert.ok(!text.includes(secret));
});

test("eine falsche Adresse hält die anderen nicht auf, und eine Absage auf Zeit wird wiederholt", () => {
  const answers = { "anna@example.com": "550 kenne ich nicht", "bert@example.com": "451 später" };
  let strict = false;
  return withMailbox(
    async (app, box) => {
      const people = {};
      for (const name of ["anna", "bert", "clara"]) {
        people[name] = await member(app, name);
        await wantMail(app, box, people[name]);
      }
      strict = true;
      for (const ask of Object.values(people)) await remind(ask, { title: "Training" });
      await until(() => box.inbox.length === 1, "Claras E-Mail");
      await settle();
      assert.deepEqual(await states(people.anna), ["failed"]);
      assert.deepEqual(await states(people.bert), ["waiting"]);
      strict = false;
      change(app, "UPDATE messages SET next_at = 0");
      await until(() => box.inbox.length === 2, "Berts E-Mail");
      assert.equal(box.inbox[1].to, "bert@example.com");
    },
    {},
    { on: (step, line) => (strict && step === "rcpt" ? answers[/<(.*)>/.exec(line)[1]] : undefined) },
  );
});

test("Fremde kommen an keine Erinnerung, und Unsinniges wird abgelehnt", () =>
  withApp(async (app) => {
    const anna = await member(app, "anna");
    const bert = await member(app, "bert");
    const place = await remind(anna, { title: "Annas Termin" }, 60_000);
    assert.equal((await visitor(app)("GET", "/api/reminders")).status, 401);
    assert.deepEqual((await bert("GET", "/api/reminders")).body, []);
    assert.equal((await bert("PUT", place, { at: Date.now() + 5000 })).status, 404);
    assert.equal((await bert("DELETE", place)).status, 404);
    for (const at of [undefined, "morgen", 1.5, Date.now() - 1000, 1e16]) {
      assert.equal((await anna("PUT", place, { at })).status, 400, String(at));
    }
    assert.equal((await anna("GET", "/api/reminders")).body.length, 1);
    assert.equal((await anna("DELETE", place)).status, 200);
    assert.deepEqual((await anna("GET", "/api/reminders")).body, []);
  }, FAST));

test("was erledigt ist, erinnert nicht mehr, und Altes geht nicht mehr als E-Mail hinaus", () =>
  withMailbox(async (app, box) => {
    const anna = await member(app, "anna");
    await wantMail(app, box, anna);
    const { body: done } = await anna("POST", "/api/entries", { title: "Schon erledigt", done: true });
    const { body: old } = await anna("POST", "/api/entries", { title: "Letzte Woche" });
    change(app, `INSERT INTO reminders VALUES ('${done.id}', 1), ('${old.id}', 2)`);
    await until(async () => (await states(anna)).length === 1, "die Nachricht");
    await settle();
    assert.deepEqual(await states(anna), ["shown"]);
    assert.deepEqual((await anna("GET", "/api/reminders")).body, []);
    assert.equal(box.inbox.length, 0);
  }));

test("im Projekt steht nur, wohin der Zugang gehört, nie ein Wert", async () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const compose = await readFile(path.join(root, "compose.yaml"), "utf8");
  for (const name of ["SMTP_HOST", "SMTP_USER", "SMTP_PASSWORD"]) assert.ok(compose.includes(`${name}: \${${name}:-}`), name);
  assert.ok(!(await readdir(root)).includes(".env"));
});
