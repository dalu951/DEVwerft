// Erzeugt mit einer veröffentlichten Fassung den Datenordner, den ihre Nutzer haben
// (ADR-0105). Die App legt alles selbst an: Hier wird nur bedient, nie eine Datei von
// Hand geschrieben. Aufruf und Ablauf stehen in docs/release.md. Neue Bereiche der App
// bekommen hier einen Schritt, ältere Fassungen überspringen ihn.
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";
import { App, git, machine } from "../app.mjs";
import { CONFIG, homeOf, invoke, pack } from "./ordner.mjs";

const version = process.argv[2];
if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) throw new Error("Aufruf: fuellen.mjs <Version>");
if (!process.env.DEVWERFT_APP) throw new Error("DEVWERFT_APP muss auf die veröffentlichte Fassung zeigen.");
if (!process.env.DEVWERFT_BEGLEITER) throw new Error("DEVWERFT_BEGLEITER muss auf das Beispiel „begleiter“ zeigen.");

// Zugangsdaten nimmt die App nur mit Schlüsselbund an: eigener D-Bus, eigener Schlüsselbund.
if (!process.env.DEVWERFT_ALTDATEN_BUS) {
  const script = 'echo -n test | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1; exec "$@"';
  const dir = execFileSync("mktemp", ["-d"], { encoding: "utf8" }).trim();
  const child = spawn("dbus-run-session", ["--", "bash", "-c", script, "x", process.execPath, ...process.argv.slice(1)], {
    stdio: "inherit",
    env: { ...process.env, DEVWERFT_ALTDATEN_BUS: "1", XDG_DATA_HOME: dir, XDG_RUNTIME_DIR: dir },
  });
  child.on("exit", (code) => process.exit(code ?? 1));
} else {
  await fill();
}

/** Git-Dienst und Modell in einem: antwortet gerade genug, damit beides gespeichert wird. */
async function service() {
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", () => {
      const send = (value) => response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(value));
      if (request.url.startsWith("/api/v1/user")) send({ login: "mia", full_name: "Mia Muster", email: "mia@localhost" });
      else if (request.url.endsWith("/models")) send({ object: "list", data: [{ id: "werft-klein", max_model_len: 32768 }] });
      else if (request.url.endsWith("/chat/completions"))
        send({
          id: "a",
          object: "chat.completion",
          model: "werft-klein",
          choices: [{ index: 0, finish_reason: "stop", message: { role: "assistant", content: "OK" } }],
          usage: { prompt_tokens: 1000, completion_tokens: 2, total_tokens: 1002 },
        });
      else response.writeHead(404, { "content-type": "application/json" }).end("{}");
    });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return { address: `http://127.0.0.1:${server.address().port}`, close: () => server.close() };
}

async function fill() {
  rmSync(homeOf(version), { recursive: true, force: true });
  mkdirSync(homeOf(version));
  const place = machine({
    Liste: {
      "liste.txt": "eins\n",
      "README.md": "# Liste\n",
      ".gitignore": ".env\n",
      ".env": "WAEHRUNG=EUR\n",
      "package.json": `${JSON.stringify({ name: "liste", private: true, scripts: { test: "node --test", dev: "sleep 600" } }, null, 2)}\n`,
      ".claude/settings.json": '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"true"}]}]}}\n',
    },
    Notizen: { "README.md": "# Notizen\n" },
  }, homeOf(version));
  place.env.DBUS_SESSION_BUS_ADDRESS = process.env.DBUS_SESSION_BUS_ADDRESS;
  const remote = await service();
  // Die Projektliste soll die App selbst schreiben.
  rmSync(join(place.home, CONFIG, "projects.json"));

  const app = await App.start(place);
  let done = 0;
  const missing = [];
  const call = (command, args) => invoke(app, command, args);
  const step = async (name, work) => {
    try {
      await work();
      done += 1;
      console.log(`ok      ${name}`);
    } catch (err) {
      missing.push(name);
      console.log(`FEHLT   ${name}: ${String(err.message).slice(0, 600)}`);
    }
  };
  const until = (what, check, limit) => app.until(what, check, limit);

  const liste = place.path("Liste");
  const notizen = place.path("Notizen");
  const products = join(place.home, "Projekte");

  await step("Projekte", async () => {
    await call("projects_add", { path: liste, name: "Einkaufsliste" });
    await call("projects_add", { path: notizen, name: null });
    await call("projects_activate", { id: "einkaufsliste" });
  });
  // Gleich zu Beginn, weil WebKit erst nach einer Weile auf die Platte schreibt.
  await step("Oberfläche", () => app.page.run(`localStorage.setItem("devwerft.simple", "1"); localStorage.setItem("devwerft.theme", "dark")`));
  await step("Einstellungen", async () => {
    await call("usage_budget_save", {
      config: { monthly_usd: 25, warn_percent: 70, per_project_usd: { [liste]: 5 }, monthly_tokens: 2000000, per_project_tokens: { [notizen]: 90000 } },
    });
    await call("check_limit_save", { limit: { minutes: 45 } });
    await call("cooldown_save", { cooldown: { days: 7 } });
    await call("ideas_save_settings", {
      settings: { enabled: false, after_steps: false, on_merge: false, interval_hours: 48, cooldown_minutes: 90, max_open: 8, harness: "claude" },
    });
    await call("autopilot_save", {
      path: liste,
      settings: { enabled: true, frequency: "daily", weekday: 2, hour: 7, dependencies: true, security: true, branches: false, triage: false, propose_updates: false, notify: false },
    });
    // Angehalten, damit beim Öffnen nichts ins Netz geht und kein Lauf dazwischenkommt.
    await call("autopilot_set_global", { paused: true, background: false, autostart: false });
    await call("security_watch_save", { repo: liste, settings: { enabled: true, interval_hours: 12, notify: false, excluded: [notizen] } });
    await call("ci_watch_settings_save", { settings: { auto_fix: true, harness: "claude", interval_secs: 900 } });
    // 0.1.1 erwartet einzelne Angaben, neuere Fassungen ein Paket.
    await call("link_settings_save", { remoteControl: true, relayUrl: null, settings: { remote_control: true, relay_url: null, history: true, follow_up: true, product: true, decide: false, changes: true } });
    await call("sandbox_save", { project: notizen, settings: { enabled: false, folders: [] } });
    await call("sandbox_save", { project: liste, settings: { enabled: true, folders: [{ path: notizen, write: true }] } });
    await call("backup_exclude", { path: notizen, excluded: true });
  });
  await step("Freigabe", async () => {
    const report = await call("trust_report", { project: liste });
    if (!report.open.length) throw new Error("nichts freizugeben");
    await call("trust_approve", { project: liste, seen: report.open.map(({ path, hash }) => ({ path, hash })) });
  });
  await step("Konto", () => call("forge_add_account", { kind: "gitea", baseUrl: remote.address, username: "mia", token: "nur-ein-test" }));
  await step("Modell", async () => {
    const profile = await call("models_save", {
      profile: { id: null, name: "Werkstatt", api: "openai", base_url: `${remote.address}/v1`, model: "werft-klein", subscription: false },
      key: "nur-ein-test",
    });
    await call("models_use_for", { harness: "opencode", id: profile.id });
    if (version !== "0.1.1") await call("models_use_alone", { harness: "kimi", id: profile.id });
    await call("models_check", { id: profile.id, onEvent: "__kanal__" });
  });
  await step("MCP-Server", () =>
    call("mcp_add_custom", {
      server: { name: "wetter", transport: { kind: "stdio", command: "true", args: [], env: {} } },
      secretEnv: { WETTER_TOKEN: "nur-ein-test" },
      token: null,
      targets: ["claude"],
      scope: "user",
      project: null,
    }),
  );
  await step("Gelernt", async () => {
    await call("learning_adopt", { project: liste, id: null, text: "Preise immer in Cent rechnen." });
    await call("learning_dismiss", { project: liste, id: "altes-muster" });
  });
  await step("Automation", async () => {
    const id = await call("automation_save", {
      id: null,
      draft: {
        project: liste,
        name: "Wochenblick",
        task: "Fass die Woche zusammen.",
        trigger: { kind: "schedule", days: [0], hour: 9, minute: 30 },
        harness: "claude",
        autonomy: "careful",
        limits: { runs_per_day: 2, monthly_usd: 3, monthly_tokens: null },
      },
    });
    await call("automation_enable", { id, enabled: false });
  });
  await step("Arbeitskopien", () => call("parallel_save_settings", { repo: liste, settings: { setup: "npm ci", carry: [".env"], place: null } }));
  await step("Aufräumregel", () => call("archive_set_rule", { afterDays: 90 }));
  await step("Meldungen", () => call("inbox_settings_save", { settings: { desktop: false, push: false, address: "", token: null } }));
  await step("Freie Sitzung", async () => {
    const start = (historyId, task) =>
      call("session_start", {
        request: { harness: "claude", workdir: liste, task, autonomy: "careful", resume: null, ask: true },
        hooks: true,
        onEvent: "__kanal__",
        historyId,
        overBudget: null,
      });
    const answered = async (historyId, id, answer) => {
      const open = await until("die Rückfrage", async () =>
        (await call("session_attach", { historyId, onEvent: "__kanal__" }))?.record.entries.find((e) => e.type === "request" && !e.answered),
      );
      await call("session_answer", { id, request: open.event.request_id, answer });
      await until("das Ende der Sitzung", async () => (await call("history_get", { id: historyId })).status !== "running");
    };
    await answered("sitzung-fertig", await start("sitzung-fertig", "Schreib einen Gruß"), { kind: "allow" });
    await answered("sitzung-nein", await start("sitzung-nein", "Räum auf"), { kind: "deny", message: null });
  });
  await step("Änderungen und Notizen dazu", async () => {
    git(liste, "add", "--all");
    git(liste, "commit", "--quiet", "-m", "feat: Gruß");
    writeFileSync(join(liste, "liste.txt"), "eins\nzwei\ndrei\n");
    await call("hunks_add_note", { repo: liste, note: { path: "liste.txt", hunk: null, line: 2, excerpt: "zwei", text: "Bitte mit Menge." } });
  });
  await step("Feature", async () => {
    await call("flow_start", {
      request: { harness: "claude", workdir: notizen, goal: "Ein Zähler", autonomy: "autonomous", publish: false, task: null, research: null, issue: null },
      hooks: false,
      onEvent: "__kanal__",
      historyId: "ablauf-fertig",
      title: "Ein Zähler",
      overBudget: null,
    });
    const record = await until("das Ende des Ablaufs", async () => {
      const found = await call("flow_history_get", { id: "ablauf-fertig" });
      return found.status !== "running" && found;
    }, 120_000);
    if (record.status !== "done") throw new Error(JSON.stringify(record).slice(-500));
  });
  await step("Ideen", async () => {
    await call("ideas_search", { repo: notizen, overBudget: null });
    await until("das Ende der Suche", async () => !(await call("ideas_list", { repo: notizen })).searching);
    const { ideas } = await call("ideas_list", { repo: notizen }).then((out) => out.book ?? out);
    if (ideas.length < 2) throw new Error("keine Ideen");
    await call("ideas_set_status", { repo: notizen, id: ideas[0].id, status: "dismissed" });
  });
  await step("Paralleler Agent", async () => {
    git(notizen, "status");
    await call("parallel_create", { repo: notizen, task: "Farben", agent: "claude" });
  });
  // Eine Zusage wartet auf den Menschen, der Rest ist angehalten.
  await step("Projektleitung", async () => {
    await call("lead_settings", { project: notizen, settings: { harness: "claude", autonomy: "careful", at_once: 2, merge: false, push: false } });
    await call("lead_say", { project: notizen, text: "Schreib zehn Teile.", overBudget: null });
    const ready = () => call("lead_board", { project: notizen }).then(({ threads }) => threads.some((pin) => pin.state === "ready"));
    await until("einen fertigen Pin", ready, 120_000);
    await call("lead_stop", { project: notizen, id: null });
    await until("die Ruhe danach", async () => (await call("lead_board", { project: notizen })).threads.every((pin) => pin.state !== "running"));
  });
  await step("Vergleich", async () => {
    await call("evals_start", {
      plan: { contenders: [{ harness: "claude", profile: null, label: "Claude Code" }], tasks: ["handoff"], attempts: 1 },
      onEvent: "__kanal__",
      overBudget: null,
    });
    await until("der Vergleich", async () => (await call("evals_history")).length && !(await call("evals_running")), 120_000);
  });

  const get = async (project) => (await call("journey_get", { project }))?.journey;
  const at = (project, what, check, limit) =>
    until(what, async () => {
      const found = await get(project);
      return found && check(found) && found;
    }, limit);
  const ask = (project) => at(project, "das Bild", (j) => j.stage === "confirm" && j.picture);
  const product = async (name, idea) => {
    const { path: project } = await call("project_create", { request: { kind: "app", parent: products, name, starter: "blank", design: null } });
    await call("projects_add", { path: project, name });
    await call("journey_start", { request: { project, name, idea, harness: "claude", language: "de", trust: false, hooks: false } });
    return project;
  };
  let finished;
  await step("Fertiges Produkt", async () => {
    finished = await product("Zähler fertig", "Ein Zähler");
    const { picture } = await ask(finished);
    picture.questions[0].answer = "Bei null";
    await call("journey_confirm", { project: finished, picture });
    await at(finished, "das fertige Produkt", (j) => j.stage === "live", 180_000);
  });
  await step("Veröffentlichung vorbereitet", () => call("publish_choose_netlify", { project: finished, name: "Mein Zähler" }));
  // Ausgeschaltet, damit beim Öffnen nichts ins Netz geht.
  await step("Wächter", () => call("uptime_save", { project: finished, enabled: false, domain: false, address: "https://zaehler.example" }));
  await step("Sicherung", async () => {
    await call("backup_run", { path: null });
    await until("die Sicherung", async () => {
      const text = readFileSync(join(place.home, CONFIG, "backup.json"), "utf8");
      return Object.values(JSON.parse(text).projects).filter((p) => p.last_ok).length >= 2;
    });
  });
  await step("Offene Frage", async () => {
    await ask(await product("Frage offen", "Noch ein Zähler"));
  });
  await step("Terminal", () => call("terminal_open", { repo: liste, script: null, cols: 80, rows: 24, onEvent: "__kanal__" }));
  await step("Handy", async () => {
    const { ticket } = await call("link_pair");
    const phone = spawn(process.env.DEVWERFT_BEGLEITER, [join(place.home, "handy.json"), ticket], { stdio: "inherit" });
    await new Promise((ok) => phone.once("exit", ok));
    await until("das Handy", async () => (await call("link_status")).devices.length);
  });
  // Als Letztes: Mitten im Bauen endet die App hart, wie beim Update.
  await step("Halbfertiges Produkt", async () => {
    const half = await product("Zähler halb", "Ein halber Zähler");
    const { picture } = await ask(half);
    mkdirSync(join(place.home, ".claude"), { recursive: true });
    writeFileSync(join(place.home, ".claude/halt"), "");
    await call("journey_confirm", { project: half, picture });
    await at(half, "das Bauen", (j) => j.stage === "build" && j.status.state === "working");
    await call("journey_limit", { project: half, limit: { unit: "minutes", max: 150 } });
    await pause(3000);
  });
  await app.close();
  remote.close();
  await pause(1500);

  pack(version, place.home);
  place.remove();
  console.log(`\n${done} angelegt, ${missing.length} fehlen: ${missing.join(", ")}`);
  process.exit(missing.length ? 1 : 0);
}
