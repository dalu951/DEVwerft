// Spielt Claude Code nach Drehbuch: kein Modell, kein Netz. Die Antworten hängen nur am
// Auftrag, den DEVwerft schickt. Kennt die Attrappe einen Auftrag nicht, scheitert sie laut.
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";
import { createInterface } from "node:readline";

const args = process.argv.slice(2);
const say = (event) => process.stdout.write(`${JSON.stringify(event)}\n`);
const SESSION = "11111111-2222-4333-8444-555555555555";
/**
 * Liegt diese Datei neben der Attrappe, weist der Anbieter ab, obwohl sich Claude Code noch für
 * angemeldet hält. Diesen Ordner darf der Agent auch abgeschottet lesen, den Heimordner nicht überall.
 */
const EXPIRED = join(import.meta.dirname, "abgelaufen");
/** Liegt diese Datei daneben, meldet jede Unterhaltung so viele Dollar. */
const COST = join(import.meta.dirname, "kosten");
/**
 * Liegt diese Datei daneben, scheitert das Bauen (ADR-0112), bis der Schritt zerlegt ist (`zerlegen`)
 * oder jemand einen Vorschlag gewählt hat (`vorschlag`).
 */
const HARD = join(import.meta.dirname, "schwer");
/** Liegt diese Datei daneben, stoßen alle Pins an ihre Nutzungsgrenze. Darin steht, bis wann (Unix-Sekunden). */
const PIN_LIMIT = join(import.meta.dirname, "grenze-pins");

/**
 * Liegt diese Datei daneben, stehen die Agenten darin an ihrer Nutzungsgrenze (ADR-0120). Je Programm
 * steht dort die Meldung, denn der Durchlauf legt die Attrappe auch als zweiten Agenten hin.
 */
const LIMITS = join(import.meta.dirname, "grenze");
const SELF = basename(import.meta.filename, ".mjs");
/** Liegt diese Datei daneben, braucht das Produkt einen Zugangsschlüssel (ADR-0129). */
const KEYED = join(import.meta.dirname, "schluessel");
/**
 * Liegt diese Datei daneben, steht darin das gewohnte Modell (ADR-0137). Der Plan hat dann zwei einfache
 * Schritte. Am zweiten scheitert jedes andere Modell. Wer baut, schreibt seinen Namen ins Produkt.
 */
const USUAL = join(import.meta.dirname, "modell");
const usual = existsSync(USUAL) ? readFileSync(USUAL, "utf8") : "attrappe";
const model = args.includes("--model") ? args[args.indexOf("--model") + 1] : usual;

if (args[0] === "--version") {
  console.log("2.1.300 (Claude Code)");
  process.exit(0);
}
if (args[0] === "auth") await account(args[1]);
if (args[0] === "plugin") {
  console.log("[]");
  process.exit(0);
}

/**
 * Anmeldung wie bei Claude Code: Der Browser zeigt einen Code, den man einfügt. Mit
 * `ATTRAPPE_ABGEMELDET` ist man es anfangs nicht.
 */
async function account(command) {
  const mark = join(homedir(), ".attrappe-angemeldet");
  const signed = () => !process.env.ATTRAPPE_ABGEMELDET || existsSync(mark);
  if (command === "login") {
    console.log("Browser öffnet sich nicht? https://claude.com/oauth/authorize?code=true");
    const { value } = await createInterface({ input: process.stdin })[Symbol.asyncIterator]().next();
    if (value === "richtig") {
      writeFileSync(mark, "");
      rmSync(EXPIRED, { force: true });
    }
  } else {
    console.log(JSON.stringify({ loggedIn: signed(), authMethod: signed() ? "claude.ai" : "none" }));
  }
  process.exit(signed() ? 0 : 1);
}

const write = (file, text) => {
  if (file.includes("/")) mkdirSync(file.slice(0, file.lastIndexOf("/")), { recursive: true });
  writeFileSync(file, text);
};
const json = (value) => `\`\`\`json\n${JSON.stringify(value)}\n\`\`\``;

const PAGE = `<!doctype html>
<html lang="de">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Zähler</title>
<style>
:root { color-scheme: light dark; }
button { font-size: 1.25rem; padding: 0.75rem 1.5rem; }
</style>
</head>
<body>
<main>
<h1>Zähler</h1>
<p>Stand: <output id="stand">0</output></p>
<button type="button" id="mehr">Eins mehr</button>
</main>
<script src="zaehler.js"></script>
</body>
</html>
`;

const WAYS = ["Der Zähler zählt nur vorwärts.", "Der Zähler zeigt nur eine Zahl."].map((title, i) => ({ title, order: `WEG-${i + 1}` }));

/** Hilfe für einen Schritt, der nicht gelingen will. */
function rescue(prompt) {
  if (prompt.includes("You are the INVESTIGATOR")) return json({ cause: "Zu viel auf einmal.", approach: "Erst die Seite, dann das Zählen." });
  if (prompt.includes("You SPLIT a step")) {
    const parts = ["Die Seite zeigt null", "Ein Klick zählt weiter"].map((title) => ({ title, description: "Klein halten.", acceptance: ["geht"], estimate_hours: 1 }));
    return json({ title: "Zähler", summary: "Zwei Teile.", subtasks: readFileSync(HARD, "utf8") === "zerlegen" ? parts : [] });
  }
  if (prompt.includes("You ADVISE a user")) return json({ ways: WAYS });
  return null;
}

/** Ob dieser Bauauftrag scheitern soll. */
function hopeless(prompt) {
  if (!existsSync(HARD)) return false;
  return !prompt.includes(readFileSync(HARD, "utf8") === "zerlegen" ? "Baue nur diesen Teil" : "WEG-2");
}

/** Ein Fehler aus dem Betrieb (ADR-0150): `server/gruss.js` stürzt ab, wenn niemand angemeldet ist. */
function mend(prompt) {
  if (!prompt.includes("Repair an error that occurred in the finished product")) return null;
  if (prompt.includes("TESTS-FIRST step")) {
    const esm = JSON.parse(readFileSync("package.json", "utf8")).type === "module";
    const load = (name, from) => (esm ? `import ${name} from "${from}";` : `const ${name} = require("${from}");`);
    write(
      "test/gruss.test.js",
      `${load("test", "node:test")}
${load("assert", "node:assert")}
${load("{ gruss }", "../server/gruss.js")}

test("grüßt auch, wenn niemand angemeldet ist", () => assert.equal(gruss(null), "Hallo du"));
`,
    );
    return "Der Test scheitert mit demselben Fehler.";
  }
  if (prompt.includes("IMPLEMENT step")) {
    halted();
    write("server/gruss.js", readFileSync("server/gruss.js", "utf8").replace("mensch.name", 'mensch?.name ?? "du"'));
    return "Ohne Anmeldung heißt es jetzt „Hallo du“.";
  }
  return null;
}

/** Erst Tests, die scheitern, dann die Umsetzung. Alle Aufgaben bauen dasselbe. */
function build(prompt) {
  const extra = prompt.match(/Zusatz (\d)/)?.[1];
  if (extra && prompt.includes("TESTS-FIRST step")) {
    write(`test/zusatz-${extra}.test.js`, `require("node:test")("Zusatz ${extra}", () => require("node:fs").readFileSync("zusatz-${extra}.txt"));\n`);
    return `Ein Test für Zusatz ${extra}, geschrieben von ${model}.`;
  }
  if (extra && (prompt.includes("IMPLEMENT step") || prompt.includes("project's checks and some failed"))) {
    if (extra === "2" && model !== usual) return "Zusatz 2 ist mir zu schwer.";
    write(`zusatz-${extra}.txt`, `${model}\n`);
    return `Zusatz ${extra} ist da.`;
  }
  const part = prompt.match(/Teil (\d+) von \d+ der Aufgabe/)?.[1];
  if (prompt.includes("TESTS-FIRST step")) {
    // Bei etwas Übernommenem bleibt, was schon darin steht.
    const before = existsSync("package.json") ? JSON.parse(readFileSync("package.json", "utf8")) : { name: "zaehler", private: true };
    write("package.json", `${JSON.stringify({ ...before, scripts: { ...before.scripts, test: "node --test" } }, null, 2)}\n`);
    write(
      "test/zaehler.test.js",
      `const test = require("node:test");
const assert = require("node:assert");
const { existsSync } = require("node:fs");
const { join } = require("node:path");

test("die Seite zählt", () => {
  assert.ok(existsSync(join(__dirname, "..", "index.html")));
  assert.ok(existsSync(join(__dirname, "..", "zaehler.js")));
});
`,
    );
    if (part) write(`test/teil-${part}.test.js`, `require("node:test")("Teil ${part}", () => require("node:fs").readFileSync("teil-${part}.txt"));\n`);
    return "Ein Test für den Zähler.";
  }
  if (prompt.includes("IMPLEMENT step")) {
    halted();
    if (hopeless(prompt)) return "Ich komme nicht weiter.";
    if (part) write(`teil-${part}.txt`, "da\n");
    write("index.html", PAGE);
    if (existsSync(KEYED)) write(".devwerft/keys.json", readFileSync(KEYED, "utf8"));
    write(
      "zaehler.js",
      `const stand = document.querySelector("#stand");
document.querySelector("#mehr").addEventListener("click", () => {
  stand.textContent = String(Number(stand.textContent) + 1);
});
`,
    );
    return "Der Zähler zählt.";
  }
  if (existsSync(HARD) && prompt.includes("project's checks and some failed")) return "Ich finde den Fehler nicht.";
  if (prompt.includes("REVIEW step")) return "Keine Befunde.";
  return null;
}

/** So lange arbeitet der Agent, damit die App mitten in der Arbeit enden kann (ADR-0105). */
const halted = () => {
  // Hinter dem Windows-Schutz sieht der Agent nur, was neben ihm liegt, nicht den Heimordner.
  const halts = [join(import.meta.dirname, "halt"), `${process.env.HOME}/.claude/halt`];
  while (halts.some((halt) => existsSync(halt))) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100);
};

/** Projektleitung (ADR-0110): zehn Teile zugleich, danach einer, der alle braucht. */
function lead(prompt) {
  if (prompt.includes("PROJECT LEAD step")) {
    if (prompt.includes("Nobody wrote to you")) return json({ reply: "Alles ist fertig: zehn Teile und das Verzeichnis.", pins: [], notes: [], stop: [] });
    const parts = Array.from({ length: 10 }, (_, i) => i + 1);
    return json({
      reply: "Ich verteile das auf zehn Pins, einer führt danach alles zusammen.",
      pins: [
        ...parts.map((n) => ({ id: `t${n}`, title: `Teil ${n} schreiben`, task: `Lege teile/teil-${n}.txt an.`, kind: "feat", files: [`teile/teil-${n}.txt`], after: [] })),
        { id: "alle", title: "Verzeichnis anlegen", task: "Lege verzeichnis.txt mit allen Teilen an.", kind: "docs", files: ["verzeichnis.txt"], after: parts.map((n) => `t${n}`) },
      ],
      notes: [],
      stop: [],
    });
  }
  if (prompt.includes("You are a PIN")) {
    halted();
    const n = prompt.match(/Lege teile\/teil-(\d+)\.txt/)?.[1];
    if (!n) {
      write("verzeichnis.txt", `${readdirSync("teile").sort().join("\n")}\n`);
      return "Das Verzeichnis nennt alle Teile.";
    }
    // Einer greift in fremde Dateien, solange er sie nicht vor sich hat. Einer liefert erst etwas Kaputtes.
    if (n === "3" && !existsSync("teile/teil-4.txt")) write("teile/teil-4.txt", "von Pin 3\n");
    write(`teile/teil-${n}.txt`, n === "5" ? "kaputt\n" : `Teil ${n}\n`);
    return `Teil ${n} liegt da.`;
  }
  if (prompt.includes("files that belong to other pins") || prompt.includes("files that other pins changed too")) return "Es geht auch ohne die fremde Datei.";
  if (prompt.includes("DEVwerft checked your work and this failed")) {
    write("teile/teil-5.txt", "Teil 5\n");
    return "Teil 5 ist heil.";
  }
  return null;
}

function answer(prompt) {
  const built = lead(prompt) ?? rescue(prompt) ?? mend(prompt) ?? build(prompt);
  if (built) return built;
  // Eine Automation (ADR-0077).
  if (prompt.includes("set up to run by itself")) return "Zwei Fragen sind offen.";
  if (prompt.includes("PLAN step")) return "Ziel: Ein Zähler auf einer Seite.\n1. Test\n2. Seite";
  if (prompt.includes("describes what they want to have")) {
    return json({
      title: "Zähler",
      summary: "Eine Seite, die mitzählt.",
      audience: "Alle, die etwas zählen",
      features: [{ title: "Zählen", detail: "Ein Klick zählt eins weiter." }],
      technology: "Eine einfache Seite im Browser.",
      storage: "browser",
      questions: [{ question: "Womit geht es los?", options: ["Bei null", "Bei eins"], recommended: 0 }],
    });
  }
  if (prompt.includes("brings along a product")) {
    return json({
      title: "Zähler",
      summary: "Eine Seite, die eine Zahl zeigt.",
      features: [{ title: "Zählen", detail: "Ein Klick zählt eins weiter." }],
      later: ["Rückwärts zählen"],
      technology: "Eine einfache Seite im Browser.",
    });
  }
  if (prompt.includes("Explain a multiple-choice question")) {
    const option = (meaning) => ({ meaning, good: "Wenn du es so magst.", mind: "Du kannst es später ändern." });
    return json({ about: "Es geht um die erste Zahl.", options: [option("Wie ein leeres Blatt."), option("Wie der erste Strich.")], advice: "Nimm die Null." });
  }
  if (prompt.includes("RESEARCH step")) {
    if (prompt.includes("Noch ein Zusatz")) {
      return json({ title: "Zusatz", summary: "Ein Schritt.", scope: "large", subtasks: [{ title: "Zusatz 3", acceptance: ["ist da"], routine: true }] });
    }
    const extras = [1, 2].map((n) => ({ title: `Zusatz ${n}`, acceptance: ["ist da"], depends_on: [n], routine: true }));
    return json({ title: "Zähler", summary: "Ein Schritt.", scope: "large", subtasks: [{ title: "Zählen", acceptance: ["zählt weiter"] }, ...(existsSync(USUAL) ? extras : [])] });
  }
  if (prompt.includes("real browser and uses every feature")) {
    return json({
      routes: [{ feature: 1, steps: [{ do: "click", on: "Eins mehr" }, { do: "expect", text: "Stand: 1" }] }],
    });
  }
  if (prompt.includes('{"ideas": [')) {
    const idea = (title, kind) => ({ kind, title, detail: "Ein Schritt.", why: "Es hilft.", effort: "small", acceptance: ["geht"] });
    return json({ ideas: [idea("Zähler zurücksetzen", "improvement"), idea("Mehr Tests schreiben", "quality"), idea("Anleitung ergänzen", "next_step")] });
  }
  if (prompt.includes("DEVwerft could not tell when")) {
    return json({ kind: "schedule", days: [0], times: ["07:00"], ci: null, task: "Den Schreibtisch aufräumen" });
  }
  if (prompt.includes("final reviewer")) return json({ title: "Prüfung", summary: "Alles gut.", subtasks: [] });
  return null;
}

const finish = (result, failed = false) =>
  say({
    type: "result",
    subtype: failed ? "error_during_execution" : "success",
    is_error: failed,
    result,
    session_id: SESSION,
    total_cost_usd: existsSync(COST) ? Number(readFileSync(COST, "utf8")) : 0,
    usage: { input_tokens: 1, output_tokens: 1 },
  });

/** Stellt eine Auswahlfrage und nennt am Ende die Antwort. */
async function question(next) {
  const options = [
    { label: "SQLite", description: "Eingebettet, dateibasiert" },
    { label: "PostgreSQL", description: "Client-Server-RDBMS" },
  ];
  const input = { questions: [{ question: "Welche Datenbank?", header: "Datenbank", options, multiSelect: false }] };
  say({ type: "control_request", request_id: "frage-1", request: { subtype: "can_use_tool", tool_name: "AskUserQuestion", input } });
  for (let line = await next(); line !== null; line = await next()) {
    const event = JSON.parse(line);
    if (event.type !== "control_response") continue;
    return finish(`Gewählt: ${Object.values(event.response.response.updatedInput?.answers ?? {}).join(", ")}`);
  }
}

/** Freie Sitzung: fragt vor dem Schreiben und beachtet die Antwort. */
async function session(task, next) {
  if (task.includes("Datenbank")) return question(next);
  say({ type: "assistant", message: { content: [{ type: "text", text: "Ich lege die Datei an." }] } });
  const input = { command: "touch gruss.txt", description: "Datei anlegen" };
  say({
    type: "control_request",
    request_id: "freigabe-1",
    request: { subtype: "can_use_tool", tool_name: "Bash", input, description: "Datei anlegen" },
  });
  for (let line = await next(); line !== null; line = await next()) {
    const event = JSON.parse(line);
    if (event.type !== "control_response") continue;
    if (event.response.response.behavior !== "allow") return finish("Nicht erlaubt, nichts geändert.");
    write("gruss.txt", `Hallo\n`);
    write("liste.txt", existsSync("liste.txt") ? readFileSync("liste.txt", "utf8").replace("eins", "eins und zwei") : "neu\n");
    return finish(`Erledigt: ${task}`);
  }
}

async function main() {
  const live = args.includes("--input-format");
  const lines = live ? createInterface({ input: process.stdin })[Symbol.asyncIterator]() : null;
  const next = async () => {
    const { value, done } = await lines.next();
    return done ? null : value;
  };
  let prompt = args[args.indexOf("-p") + 1];
  if (live) {
    const { content } = JSON.parse(await next()).message;
    prompt = typeof content === "string" ? content : content.map((part) => part.text ?? "").join("\n");
  }
  say({ type: "system", subtype: "init", session_id: SESSION, model });
  const expired = existsSync(EXPIRED);
  const pinned = existsSync(PIN_LIMIT) && prompt.includes("You are a PIN");
  const limit = pinned ? `Claude AI usage limit reached|${readFileSync(PIN_LIMIT, "utf8")}` : existsSync(LIMITS) && JSON.parse(readFileSync(LIMITS, "utf8"))[SELF];
  const known = !expired && !limit && answer(prompt);
  if (limit) finish(limit, true);
  else if (expired) finish("Invalid API key · Please run /login", true);
  else if (known) finish(known);
  else if (args.includes("stdio")) await session(prompt.split("\n")[0], next);
  else finish(`Die Attrappe kennt diesen Auftrag nicht: ${prompt.slice(0, 300)}`, true);
  // Wie Claude Code: bleibt da, bis DEVwerft stdin schließt.
  if (live) while ((await next()) !== null);
}

main();
