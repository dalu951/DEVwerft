// Startet die gebaute App in einem eigenen Heimordner und bedient sie nur mit der
// Tastatur (ADR-0085). Eine Maus gibt es hier absichtlich nicht.
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { KEY, launch } from "./webdriver.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..");
const binary = process.env.DEVWERFT_APP ?? join(root, "target/debug/devwerft");
const axe = readFileSync(join(root, "node_modules/axe-core/axe.min.js"), "utf8");
/** Hier liegt, was bei einem Fehler hilft: Bild, Text der Seite und Ausgabe der App. */
const evidence = join(root, "target/e2e");

/** So viele Tabulator-Schritte darf ein Weg höchstens brauchen. */
const MAX_TABS = 250;
const PATIENCE = 60_000;

/** Läuft in der Seite: worauf die Tastatur gerade steht. */
const FOCUS = `
  const el = document.activeElement;
  if (!el || el === document.body) return null;
  const clean = (text) => (text ?? "").replace(/\\s+/g, " ").trim();
  const byId = (ids) => clean((ids ?? "").split(" ").map((id) => document.getElementById(id)?.textContent ?? "").join(" "));
  const field = ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName);
  const label = field ? clean([...(el.labels ?? [])].map((l) => {
    const copy = l.cloneNode(true);
    copy.querySelectorAll("select, textarea").forEach((n) => n.remove());
    return copy.textContent;
  }).join(" ")) : "";
  const style = getComputedStyle(el);
  const box = el.getBoundingClientRect();
  return {
    name: clean(el.getAttribute("aria-label")) || byId(el.getAttribute("aria-labelledby")) || label
      || (field ? clean(el.placeholder) : clean(el.textContent)) || clean(el.title),
    tag: el.tagName.toLowerCase(),
    ring: style.outlineStyle !== "none" && parseFloat(style.outlineWidth) > 0,
    shown: box.width > 0 && box.height > 0 && box.bottom > 0 && box.top < innerHeight,
    html: el.outerHTML.slice(0, 160),
  };`;

const matches = (name, wanted) => (wanted instanceof RegExp ? wanted.test(name) : name === wanted);

export function git(dir, ...args) {
  return execFileSync("git", args, { cwd: dir, encoding: "utf8" }).trim();
}

/**
 * Ein Rechner für einen Durchlauf: Heimordner, Programme und Projekte.
 * `projects` sind Ordnernamen mit Dateien, das erste ist gewählt. `home` ist der
 * Heimordner, sonst ein neuer.
 */
export function machine(projects = {}, home = mkdtempSync(join(tmpdir(), "devwerft-e2e-"))) {
  const bin = join(home, "bin");
  mkdirSync(bin);
  for (const file of readdirSync(join(here, "attrappen"))) {
    copyFileSync(join(here, "attrappen", file), join(bin, file));
    chmodSync(join(bin, file), 0o755);
  }
  writeFileSync(
    join(home, ".gitconfig"),
    "[user]\n\tname = Durchlauf\n\temail = durchlauf@localhost\n[init]\n\tdefaultBranch = main\n",
  );
  const list = Object.entries(projects).map(([name, files], i) => {
    const path = join(home, "Projekte", name);
    mkdirSync(path, { recursive: true });
    git(path, "init", "--quiet", "--initial-branch=main");
    for (const [file, text] of Object.entries(files)) {
      mkdirSync(dirname(join(path, file)), { recursive: true });
      writeFileSync(join(path, file), text);
    }
    git(path, "add", "--all");
    git(path, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "--quiet", "-m", "chore: Anfang");
    return { id: `p${i + 1}`, name, path, opened: 100 - i };
  });
  if (list.length) {
    const config = join(home, ".config/dev.devwerft.app");
    mkdirSync(config, { recursive: true });
    writeFileSync(join(config, "projects.json"), JSON.stringify({ projects: list, active: "p1" }));
  }
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([name]) => !/^(XDG_|GIT_|NODE_|npm_|ANTHROPIC_|CLAUDE|OPENAI_|DBUS_)/.test(name)),
  );
  return {
    home,
    path: (name) => join(home, "Projekte", name),
    read: (...parts) => readFileSync(join(home, "Projekte", ...parts), "utf8"),
    env: {
      ...env,
      HOME: home,
      LANG: "C.UTF-8",
      PATH: `${bin}${delimiter}${process.env.PATH}`,
      // Kein Anschluss an die Dienste des Rechners, auf dem der Durchlauf läuft.
      DBUS_SESSION_BUS_ADDRESS: "disabled:",
      NO_AT_BRIDGE: "1",
    },
    remove: () => rmSync(home, { recursive: true, force: true, maxRetries: 20 }),
  };
}

export class App {
  /** Stellen, an denen die Tastatur stand, ohne dass man es sieht. */
  unseen = new Map();

  static async start(place, { fresh = false } = {}) {
    if (!existsSync(binary)) {
      throw new Error(`${binary} fehlt. Zuerst: npm run build && cargo build -p devwerft --features tauri/custom-protocol`);
    }
    const app = new App();
    await app.open(place);
    if (!fresh) {
      await app.page.run(`localStorage.setItem("devwerft.locale", "de");
        localStorage.setItem("devwerft.onboarding", "done");
        window.vorher = true;
        location.reload();`);
      await app.until("die Seitenleiste", () => app.page.run(`return !window.vorher && !!document.querySelector("nav .palette-btn")`));
    }
    return app;
  }

  async open(place) {
    this.page = await launch(binary, place.env);
    await this.until("die Oberfläche", () => this.page.run(`return !!document.querySelector("nav")`));
  }

  /** Beendet die App hart und öffnet sie auf demselben Rechner neu. */
  async restart(place) {
    await this.close();
    await this.open(place);
  }

  async until(what, check, limit = PATIENCE) {
    const end = Date.now() + limit;
    let last;
    while (Date.now() < end) {
      try {
        const found = await check();
        if (found) return found;
        last = undefined;
      } catch (err) {
        last = err;
      }
      await pause(100);
    }
    throw new Error(`Nach ${limit / 1000} s fehlt ${what}${last ? `: ${last.message}` : ""}`);
  }

  text = () => this.page.run("return document.body.innerText");
  sees = (text, limit) => this.until(`„${text}“`, async () => (await this.text()).includes(text), limit);
  focus = () => this.page.run(FOCUS);
  press = (...keys) => this.page.press(...keys);
  type = (text) => this.page.type(text);

  async tab(back = false) {
    await (back ? this.press(KEY.shift, KEY.tab) : this.press(KEY.tab));
    const hidden = (at) => at && (!at.ring || !at.shown);
    let spot = await this.focus();
    if (hidden(spot)) {
      // Das Blättern zum Element kann einen Augenblick dauern.
      await pause(150);
      spot = await this.focus();
      if (hidden(spot)) this.unseen.set(spot.html, `${spot.name}: ${spot.ring ? "außerhalb des Fensters" : "ohne Rahmen"}`);
    }
    return spot;
  }

  /** Geht mit der Tabulatortaste zu einem Bedienelement mit diesem Namen. */
  async reach(name) {
    const passed = [];
    for (let i = 0; i < MAX_TABS; i++) {
      const spot = await this.tab();
      if (spot && matches(spot.name, name)) return spot;
      passed.push(spot?.name ?? "–");
    }
    throw new Error(`„${name}“ ist mit der Tastatur nicht erreichbar. Zuletzt: ${passed.slice(-40).join(" | ")}`);
  }

  /** Wartet, bis es das Element gibt und es bedienbar ist, und löst es dann aus. */
  async use(name, key = KEY.enter) {
    await this.ready(name);
    await this.reach(name);
    await this.press(key);
  }

  ready(name) {
    const source = name instanceof RegExp ? name.source : null;
    return this.until(`das Bedienelement „${name}“`, () =>
      this.page.run(
        `const [name, source] = arguments;
         const clean = (text) => (text ?? "").replace(/\\s+/g, " ").trim();
         return [...document.querySelectorAll("button, a[href], input, select, textarea, summary")].some((el) => {
           if (el.disabled || el.closest("[inert]") || !el.getClientRects().length) return false;
           const names = [el.getAttribute("aria-label"), el.textContent, el.placeholder, ...[...(el.labels ?? [])].map((l) => l.textContent)].map(clean);
           return names.some((n) => (source ? new RegExp(source).test(n) : n === name));
         });`,
        source ? null : name,
        source,
      ),
    );
  }

  /** Schwere Verstöße auf der offenen Seite, hell und dunkel. */
  async barriers(where) {
    const found = [];
    // Als Teil des Skripts und nicht über eval: Das verbietet die Seite zu Recht.
    if (!(await this.page.run("return !!window.axe"))) await this.page.run(axe);
    for (const theme of ["light", "dark"]) {
      const result = await this.page.runAsync(
        `const [theme, done] = arguments;
         const root = document.documentElement;
         const before = [root.getAttribute("data-theme"), root.style.colorScheme];
         root.setAttribute("data-theme", theme);
         root.style.colorScheme = theme;
         requestAnimationFrame(() => axe.run(document, { resultTypes: ["violations"] }).then(
           ({ violations }) => done(violations.filter((v) => ["serious", "critical"].includes(v.impact)).flatMap((v) =>
             v.nodes.map((n) => [v.id, n.target.join(" "), n.failureSummary.split("\\n").slice(1).join(" ").trim(), n.html.slice(0, 160)]))),
           (err) => done([["axe", String(err), "", ""]]),
         ).finally(() => {
           if (before[0] === null) root.removeAttribute("data-theme"); else root.setAttribute("data-theme", before[0]);
           root.style.colorScheme = before[1];
         }));`,
        theme,
      );
      for (const [rule, target, why, html] of result) found.push(`${where} (${theme}) ${rule}: ${target}\n    ${why}\n    ${html}`);
    }
    return found;
  }

  async close() {
    await this.page?.close();
  }

  async keepEvidence(name) {
    mkdirSync(evidence, { recursive: true });
    const base = join(evidence, name.replace(/[^\p{L}\p{N}]+/gu, "-"));
    await this.page.picture().then((png) => writeFileSync(`${base}.png`, png)).catch(() => {});
    const text = await this.text().catch((err) => String(err));
    writeFileSync(`${base}.txt`, `${text}\n\n--- Ausgabe ---\n${this.page.output()}`);
  }
}

export { KEY };
