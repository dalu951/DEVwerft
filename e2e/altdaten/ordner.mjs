// Datenordner veröffentlichter Fassungen ablegen und wieder aufbauen (ADR-0105).
//
// Was die App als Text schreibt, liegt offen unter config/ und data/. Alles andere steckt
// in rest.tar.gz: Git nimmt keine Repositories im Repository auf.
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { machine } from "../app.mjs";

export const CONFIG = ".config/dev.devwerft.app";
export const DATA = ".local/share/dev.devwerft.app";

const windows = process.platform === "win32";
const here = dirname(fileURLToPath(import.meta.url));
/** Reiner Text im Datenordner. */
const OPEN = ["evals", "flows", "history", "ideas", "journeys.json", "publications.json", "terminals.json", "usage.jsonl"];
/** Hält die App selbst wieder her, gehört niemandem oder gilt nur auf diesem Rechner. */
const CACHES = ["CacheStorage", "WebKitCache", "agenten-cache", "diagnose", "hsts-storage.sqlite", "mediakeys", "storage"];

/** Welche Fassungen abgelegt sind, die neueste zuletzt. */
export const VERSIONS = readdirSync(here)
  .filter((name) => /^\d+\.\d+\.\d+$/.test(name))
  .sort((a, b) => a.localeCompare(b, "en", { numeric: true }));

/**
 * Immer derselbe Ordner: In den Daten stehen ganze Pfade, und manche Dateinamen sind
 * aus ihnen berechnet.
 */
export const homeOf = (version) => `/tmp/devwerft-altdaten-${version}`;

export function pack(version, home) {
  const target = join(here, version);
  rmSync(target, { recursive: true, force: true });
  mkdirSync(join(target, "data"), { recursive: true });
  cpSync(join(home, CONFIG), join(target, "config"), { recursive: true });
  for (const name of OPEN) if (existsSync(join(home, DATA, name))) cpSync(join(home, DATA, name), join(target, "data", name), { recursive: true });
  const rest = readdirSync(join(home, DATA)).filter((name) => !OPEN.includes(name) && !CACHES.includes(name));
  execFileSync("tar", ["czf", join(target, "rest.tar.gz"), "-C", home, "Projekte", ...rest.map((name) => join(DATA, name))]);
}

/**
 * Ein Rechner, auf dem `version` bis eben lief. Der Agent hält an, bis `release` ihn weitermachen
 * lässt. Unter Windows fehlen die Projekte: Ihre Pfade gelten nur auf dem Rechner der Vorlage.
 */
export function unpack(version) {
  const home = homeOf(version);
  rmSync(home, { recursive: true, force: true });
  mkdirSync(home, { recursive: true });
  const place = machine({}, home);
  if (!windows) execFileSync("tar", ["xzf", join(here, version, "rest.tar.gz"), "-C", home]);
  const config = windows ? join(place.env.APPDATA, "dev.devwerft.app") : join(home, CONFIG);
  const data = windows ? config : join(home, DATA);
  cpSync(join(here, version, "config"), config, { recursive: true });
  cpSync(join(here, version, "data"), data, { recursive: true });
  const halt = join(home, ".claude/halt");
  mkdirSync(dirname(halt), { recursive: true });
  writeFileSync(halt, "");
  // So stehen die Pfade in den Daten, auch unter Windows.
  return { ...place, config, data, path: (name) => `${home}/Projekte/${name}`, release: () => rmSync(halt, { force: true }) };
}

/** Ruft einen Befehl der App auf wie ihre Oberfläche. `"__kanal__"` wird zu einem Kanal. */
export async function invoke(app, command, args = {}) {
  const answer = await app.page.runAsync(
    `const [command, args, done] = arguments;
     const tauri = window.__TAURI_INTERNALS__;
     for (const name in args) if (args[name] === "__kanal__") args[name] = "__CHANNEL__:" + tauri.transformCallback(() => {});
     tauri.invoke(command, args).then((ok) => done({ ok: ok ?? null }), (err) => done({ err: typeof err === "string" ? err : JSON.stringify(err) }));`,
    command,
    args,
  );
  if ("err" in answer) throw new Error(`${command}: ${answer.err}`);
  return answer.ok;
}
