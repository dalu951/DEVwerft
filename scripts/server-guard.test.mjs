// Der kleine Wächter auf dem eigenen Server (ADR-0164) gegen ein nachgebautes Docker und einen
// nachgebauten Mailserver. Auf einem echten Server prüft ihn publish_server_docker.rs.
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const core = resolve(import.meta.dirname, "../crates/devwerft-core/src");
const login = join(core, "project/starters/login");
const TICK = 30;
const PRODUCT = { title: "Notizen", url: "https://notizen.example.de", to: "ich@example.de", language: "de", zone: "Europe/Berlin" };

let dir, guard, mailbox, docker, product, now;

/** So viel von Docker, wie der Wächter benutzt. */
async function openDocker() {
  const state = { id: "a1", crashes: 0, running: true, env: [], restarts: 0, there: true, onRestart: () => {} };
  const server = http.createServer((request, response) => {
    const url = new URL(request.url, "http://docker");
    const say = (value, code = 200) => response.writeHead(code).end(JSON.stringify(value));
    if (url.pathname === "/containers/json") {
      expect(JSON.parse(url.searchParams.get("filters")).label).toEqual(["com.docker.compose.project=dw-notizen", "com.docker.compose.service=app"]);
      return say(state.there ? [{ Id: state.id }] : []);
    }
    if (request.method === "POST") {
      expect(url.pathname).toBe(`/containers/${state.id}/restart`);
      state.restarts += 1;
      state.crashes = 0;
      state.onRestart();
      return say({}, 204);
    }
    say({
      Id: state.id,
      RestartCount: state.crashes,
      State: { Running: state.running },
      Config: { Env: state.env },
      NetworkSettings: { Networks: { "devwerft-web": { IPAddress: state.running ? "127.0.0.1" : "" } } },
    });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return Object.assign(state, { server, port: server.address().port });
}

async function openProduct() {
  const state = { code: 200, hosts: new Set() };
  const server = http.createServer((request, response) => {
    state.hosts.add(request.headers.host);
    response.writeHead(state.code).end("x");
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return Object.assign(state, { server, port: server.address().port });
}

const stored = () => JSON.parse(readFileSync(join(dir, "stand/dw-notizen.json"), "utf8"));
const order = (over = {}) => writeFileSync(join(dir, "produkte/dw-notizen.json"), JSON.stringify({ ...PRODUCT, ...over }));

function wake(over = {}) {
  return guard.watch({
    dir,
    docker: { host: "127.0.0.1", port: docker.port },
    port: product.port,
    locked: async (work) => (await work(), true),
    clock: () => now,
    ...over,
  });
}

/** Lässt den Wächter `count` Mal nachsehen. */
async function pass(round, count) {
  for (let i = 0; i < count; i += 1) {
    await round();
    now += TICK;
  }
}

beforeEach(async () => {
  dir = mkdtempSync(join(tmpdir(), "waechter-"));
  for (const name of ["produkte", "stand"]) mkdirSync(join(dir, name));
  copyFileSync(join(core, "publish/server/guard/wache.mjs"), join(dir, "wache.mjs"));
  copyFileSync(join(login, "server/mail.js"), join(dir, "mail.mjs"));
  guard = await import(/* @vite-ignore */ pathToFileURL(join(dir, "wache.mjs")).href);
  const { openMailbox } = await import(/* @vite-ignore */ pathToFileURL(join(login, "test/mailbox.js")).href);
  mailbox = await openMailbox();
  [docker, product] = await Promise.all([openDocker(), openProduct()]);
  const { host, port, user, password } = mailbox.access;
  docker.env = ["PUBLIC_URL=https://notizen.example.de", `SMTP_HOST=${host}`, `SMTP_PORT=${port}`, `SMTP_USER=${user}`, `SMTP_PASSWORD=${password}`];
  now = Date.UTC(2027, 0, 15, 12) / 1000;
  order();
});

afterEach(async () => {
  vi.restoreAllMocks();
  await mailbox.close();
  for (const { server } of [docker, product]) {
    server.closeAllConnections();
    server.close();
  }
  rmSync(dir, { recursive: true, force: true });
});

describe("Wächter auf dem eigenen Server", () => {
  it("schweigt, solange alles läuft", async () => {
    await pass(wake(), 30);
    expect(stored()).toMatchObject({ events: [], mailbox: true });
    expect(now - stored().seen).toBeLessThan(6 * 60);
    expect([...product.hosts]).toEqual(["notizen.example.de"]);
    expect([docker.restarts, mailbox.calls]).toEqual([0, 0]);
  });

  it("meldet einen Absturz genau einmal, auch nach einem eigenen Neustart", async () => {
    let round = wake();
    await pass(round, 2);
    docker.crashes = 1; // Docker hat es selbst wieder gestartet.
    const at = now;
    await pass(round, 2);
    expect(mailbox.inbox).toHaveLength(0);
    round = wake();
    await pass(round, 40);
    expect(docker.restarts).toBe(0);
    expect(mailbox.inbox).toHaveLength(1);
    const [mail] = mailbox.inbox;
    expect(mail.to).toBe("ich@example.de");
    expect(mail.subject).toBe("„Notizen“ war abgestürzt und läuft wieder");
    expect(mail.text).toContain("15. Januar 2027 um 13:01");
    expect(stored().events).toEqual([{ kind: "crash", at, until: at + 4 * TICK, restarted: null, mail: "sent" }]);
  });

  it("startet ein stummes Produkt einmal neu", async () => {
    const round = wake();
    await pass(round, 1);
    product.code = 502;
    docker.onRestart = () => (product.code = 200);
    const at = now;
    await pass(round, 40);
    expect(docker.restarts).toBe(1);
    expect(mailbox.inbox.map((m) => m.subject)).toEqual(["„Notizen“ hat nicht geantwortet und läuft wieder"]);
    expect(mailbox.inbox[0].text).toContain("hat es neu gestartet");
    expect(stored().events).toMatchObject([{ kind: "silent", at, restarted: at + 2 * TICK, mail: "sent" }]);
  });

  it("ein einzelner Aussetzer zählt nicht", async () => {
    const round = wake();
    for (let i = 0; i < 5; i += 1) {
      product.code = 500;
      await pass(round, 2);
      product.code = 200;
      await pass(round, 1);
    }
    expect(stored().events).toEqual([]);
  });

  it("sagt einmal Bescheid, wenn der Neustart nicht hilft, und merkt sich das Ende", async () => {
    const round = wake();
    await pass(round, 1);
    product.code = 500;
    await pass(round, 60);
    expect([docker.restarts, mailbox.inbox.length]).toEqual([1, 1]);
    expect(mailbox.inbox[0].subject).toBe("„Notizen“ ist ausgefallen");
    expect(stored().events[0].until).toBeNull();
    product.code = 200;
    await pass(round, 10);
    expect(mailbox.inbox).toHaveLength(1);
    expect(stored().events[0].until).not.toBeNull();
  });

  it("ständige Abstürze sind eine Störung und eine Nachricht", async () => {
    const round = wake();
    await pass(round, 1);
    for (let i = 0; i < 40; i += 1) {
      docker.crashes += 1;
      await pass(round, 1);
    }
    expect(mailbox.inbox.map((m) => m.subject)).toEqual(["„Notizen“ ist ausgefallen"]);
    expect(stored().events).toHaveLength(1);
  });

  it("weitere kurze Ausfälle am selben Tag stehen nur im Verlauf", async () => {
    const round = wake();
    await pass(round, 1);
    for (let i = 0; i < 3; i += 1) {
      docker.crashes += 1;
      await pass(round, 20);
    }
    expect(mailbox.inbox).toHaveLength(1);
    expect(stored().events.map((e) => e.mail)).toEqual(["sent", "muted", "muted"]);
    now += 24 * 3600;
    docker.crashes += 1;
    await pass(round, 20);
    expect(mailbox.inbox).toHaveLength(2);
  });

  it("hält sich bei Übertragungen heraus und beginnt mit der neuen Fassung neu", async () => {
    let busy = false;
    const locked = async (work) => (busy ? false : (await work(), true));
    const round = wake({ locked });
    await pass(round, 1);
    busy = true;
    product.code = 502;
    await pass(round, 20);
    expect(stored().events).toEqual([]);
    busy = false;
    product.code = 200;
    Object.assign(docker, { id: "b2", crashes: 2 });
    await pass(round, 20);
    docker.there = false; // Offline genommen.
    await pass(round, 20);
    expect(stored().events).toEqual([]);
    expect(docker.restarts).toBe(0);
  });

  it("versucht es später noch einmal, wenn der Mailserver nicht will", async () => {
    await mailbox.close();
    const round = wake();
    await pass(round, 1);
    docker.crashes = 1;
    await pass(round, 10);
    expect(stored().events[0].mail).toBeNull();
    const { openMailbox } = await import(/* @vite-ignore */ pathToFileURL(join(login, "test/mailbox.js")).href);
    mailbox = await openMailbox();
    Object.assign(docker, { id: "a1", env: docker.env.map((line) => line.replace(/^SMTP_PORT=.*/, `SMTP_PORT=${mailbox.access.port}`)) });
    await pass(wake(), 30);
    expect(mailbox.inbox).toHaveLength(1);
    expect(stored().events[0].mail).toBe("sent");
  });

  it("gibt nach einem Tag auf und schickt nichts Unklares noch einmal", async () => {
    const down = new Set(["auth"]);
    await mailbox.close();
    const { openMailbox } = await import(/* @vite-ignore */ pathToFileURL(join(login, "test/mailbox.js")).href);
    mailbox = await openMailbox({ on: (step) => (down.has(step) ? (step === "auth" ? "535 nein" : null) : undefined) });
    docker.env = docker.env.map((line) => line.replace(/^SMTP_PORT=.*/, `SMTP_PORT=${mailbox.access.port}`));
    const round = wake();
    await pass(round, 1);
    docker.crashes = 1;
    await pass(round, 8);
    now += 25 * 3600;
    await pass(round, 1);
    expect(stored().events[0].mail).toBe("failed");
    down.clear();
    down.add("end");
    docker.crashes = 2;
    await pass(round, 40);
    expect(stored().events[1].mail).toBe("unclear");
    expect(mailbox.inbox).toHaveLength(1);
  });

  it("passt auch ohne Postfach oder Empfänger auf", async () => {
    for (const change of [() => order({ to: null }), () => (docker.env = ["PUBLIC_URL=https://notizen.example.de"])]) {
      change();
      docker.id += "x";
      docker.crashes = 0;
      const round = wake();
      await pass(round, 1);
      docker.crashes = 1;
      await pass(round, 10);
      expect(stored().events.at(-1).mail).toBe("off");
    }
    expect(stored().mailbox).toBe(false);
    expect(mailbox.calls).toBe(0);
  });

  it("nennt die Zeit, in der niemand aufpasste", async () => {
    await pass(wake(), 1);
    const from = stored().seen;
    now += 3600;
    await pass(wake(), 1);
    expect(stored().events).toEqual([{ kind: "gap", at: from, until: from + 3600 + TICK }]);
    expect(mailbox.calls).toBe(0);
  });

  it("schreibt auch auf Englisch, und eine kaputte Zeile hält nichts auf", async () => {
    order({ language: "en", zone: "Unsinn" });
    writeFileSync(join(dir, "produkte/dw-kaputt.json"), "{");
    writeFileSync(join(dir, "stand/dw-notizen.json"), "{");
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const round = wake();
    await pass(round, 1);
    docker.crashes = 1;
    await pass(round, 10);
    expect(mailbox.inbox[0].subject).toBe("“Notizen” crashed and is running again");
    expect(mailbox.inbox[0].text).toContain("January 15, 2027");
    expect(errors).toHaveBeenCalled();
  });

  it("schickt auf Wunsch eine Probe und sagt, woran es liegt", async () => {
    const probe = () => guard.probe("dw-notizen", { dir, docker: { host: "127.0.0.1", port: docker.port } });
    expect(await probe()).toEqual({ result: "sent" });
    expect(mailbox.inbox[0].subject).toBe("Probe: Der Wächter für „Notizen“ erreicht dich");
    docker.env = docker.env.map((line) => line.replace(/^SMTP_PASSWORD=.*/, "SMTP_PASSWORD=falsch"));
    expect(await probe()).toEqual({ result: "access", code: 535 });
    docker.env = [];
    expect(await probe()).toEqual({ result: "no-mailbox" });
    docker.there = false;
    expect(await probe()).toEqual({ result: "no-product" });
  });
});
