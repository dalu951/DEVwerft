// Steuert die laufende App über den Debug-Anschluss von WebView2 und prüft,
// was Agenten im Paket können. Aufruf: node probe.mjs <projektordner> <modell-port>
import { writeFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";

const [project, modelPort] = process.argv.slice(2);
const results = {};
let ws;
let next = 0;
const waiting = new Map();

async function connect() {
  for (let i = 0; i < 90; i++) {
    try {
      const pages = await (await fetch("http://127.0.0.1:9222/json")).json();
      const page = pages.find((p) => p.type === "page" && !p.url.startsWith("about:"));
      if (page) {
        ws = new WebSocket(page.webSocketDebuggerUrl);
        await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
        ws.onmessage = (m) => {
          const data = JSON.parse(m.data);
          waiting.get(data.id)?.(data);
          waiting.delete(data.id);
        };
        return;
      }
    } catch { /* App startet noch */ }
    await sleep(1000);
  }
  throw new Error("App nicht erreichbar");
}

const send = (method, params) => new Promise((ok) => {
  const id = ++next;
  waiting.set(id, ok);
  ws.send(JSON.stringify({ id, method, params }));
});

async function run(code) {
  const { result } = await send("Runtime.evaluate", { expression: `(async () => { ${code} })()`, awaitPromise: true, returnByValue: true });
  if (result.exceptionDetails) {
    const e = result.exceptionDetails.exception;
    throw new Error(e?.value ?? e?.description ?? JSON.stringify(result.exceptionDetails));
  }
  return result.result.value;
}

const invoke = (cmd, args = {}) => run(`return await window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)});`);

/** Ruft einen Befehl mit Kanal auf und sammelt Ereignisse, bis `end` passt. */
const withChannel = (cmd, args, end, ms, after = "") => run(`
  const t = window.__TAURI_INTERNALS__; const events = [];
  const channel = "__CHANNEL__:" + t.transformCallback((m) => { if ("message" in m) events.push(m.message); });
  const value = await t.invoke(${JSON.stringify(cmd)}, { ...${JSON.stringify(args)}, onEvent: channel });
  ${after}
  const until = Date.now() + ${ms}; const end = ${end};
  while (Date.now() < until && !events.some(end)) await new Promise((r) => setTimeout(r, 300));
  return { value, events: JSON.stringify(events).slice(-5000) };`);

async function step(name, fn) {
  const start = Date.now();
  try {
    results[name] = { ok: true, value: await fn() };
  } catch (e) {
    results[name] = { ok: false, error: String(e.message ?? e) };
  }
  results[name].ms = Date.now() - start;
  console.log(name, JSON.stringify(results[name]).slice(0, 3000));
}

await connect();
await sleep(4000);
await step("projekt", () => invoke("projects_add", { path: project, name: "Probe" }));
await step("agenten", () => invoke("harnesses"));
await step("profil", async () => {
  const p = await invoke("models_save", {
    profile: { id: null, name: "Probe", api: "anthropic", base_url: `http://127.0.0.1:${modelPort}`, model: "test-modell", subscription: false },
    key: "nur-ein-test",
  });
  await invoke("models_use_for", { harness: "claude", id: p.id });
  return p;
});
await step("einrichtung", () => invoke("setup_prepare", { harness: "claude", workdir: project, hooks: false }));
await step("sitzung", () => withChannel("session_start", {
  request: { harness: "claude", workdir: project, task: "Lege hallo.txt an", autonomy: "careful", resume: null, ask: false },
  hooks: false, historyId: null, overBudget: null,
}, `(e) => JSON.stringify(e).includes("inished")`, 180000));
const shot = await send("Page.captureScreenshot", { format: "png" });
if (shot.result?.data) writeFileSync("ergebnis.png", Buffer.from(shot.result.data, "base64"));
writeFileSync("ergebnis.json", JSON.stringify(results, null, 2));
process.exit(0);
