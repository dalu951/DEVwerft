// Ein Rechner ohne Git, Node.js und Agent (ADR-0104). Node.js kommt als Archiv von einem
// eigenen Server, der Agent aus einem nachgebauten Paketverzeichnis über das echte npm.
// Unter Linux gilt das auch für Git, unter Windows kommt es wirklich vom Hersteller.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { clear, environment } from "./app.mjs";

const windows = process.platform === "win32";
const attrappen = join(dirname(fileURLToPath(import.meta.url)), "attrappen");
/** Diese Fassung verlangt die App von npm. */
export const claude = JSON.parse(readFileSync(new URL("../crates/devwerft-core/src/harness/checked-versions.json", import.meta.url), "utf8")).find(
  ({ agent }) => agent === "claude",
);
/** Was auf dem leeren Rechner nicht zu finden sein darf. */
const ABSENT = /^(git.*|node.*|npm|npx|corepack|claude|codex|kimi|opencode|gemini|agy|qwen|ecc)$/;

const find = (name) => execFileSync(windows ? "where" : "which", [name], { encoding: "utf8" }).split(/\r?\n/)[0];

/** Das Node.js, mit dem dieser Durchlauf läuft, so gepackt wie vom Hersteller. */
function packNode(dir) {
  const from = windows ? dirname(process.execPath) : dirname(dirname(process.execPath));
  const to = join(dir, "node-gepackt");
  const program = windows ? to : join(to, "bin");
  mkdirSync(program, { recursive: true });
  copyFileSync(process.execPath, join(program, basename(process.execPath)));
  const modules = windows ? "node_modules/npm" : "lib/node_modules/npm";
  cpSync(join(from, modules), join(to, modules), { recursive: true });
  if (windows) copyFileSync(join(from, "npm.cmd"), join(to, "npm.cmd"));
  else symlinkSync("../lib/node_modules/npm/bin/npm-cli.js", join(program, "npm"));
  return pack(dir, "node-gepackt", `node.${windows ? "zip" : "tar.gz"}`);
}

/** Das Git dieses Rechners. Die Ordner, die unser Startskript nennt, gelten für es nicht. */
function packGit(dir) {
  const bin = join(dir, "git-gepackt", "bin");
  mkdirSync(bin, { recursive: true });
  writeFileSync(
    join(bin, "git"),
    `#!/bin/sh\nunset GIT_EXEC_PATH GIT_TEMPLATE_DIR GIT_CONFIG_SYSTEM\nexec "${realpathSync(find("git"))}" "$@"\n`,
    { mode: 0o755 },
  );
  return pack(dir, "git-gepackt", "git.tar.gz");
}

/** Unter Windows packt das mitgelieferte `tar` auch Zip-Dateien. */
function pack(dir, folder, file) {
  const tar = windows ? join(process.env.SystemRoot, "System32", "tar.exe") : "tar";
  execFileSync(tar, file.endsWith(".zip") ? ["-a", "-cf", file, folder] : ["-czf", file, folder], { cwd: dir });
  return readFileSync(join(dir, file));
}

const gitVersion = () => execFileSync("git", ["--version"], { encoding: "utf8" }).trim().replace("git version ", "");

/** Ein Paket für npm mit einem Programm aus `attrappen`. */
function packTool(dir, name, version, program) {
  const folder = join(dir, `paket-${program}`);
  mkdirSync(join(folder, "package"), { recursive: true });
  const manifest = { name, version, type: "module", bin: { [program]: "start.mjs" } };
  writeFileSync(join(folder, "package", "package.json"), JSON.stringify(manifest));
  // Nennt der Agent eine andere Fassung als sein Paket, nimmt DEVwerft sie zurück (ADR-0118).
  const code = readFileSync(join(attrappen, `${program}.mjs`), "utf8").replace(/"\d+\.\d+\.\d+ \(Claude Code\)"/, `"${version} (Claude Code)"`);
  writeFileSync(join(folder, "package", "start.mjs"), `#!/usr/bin/env node\n${code}`);
  return { name, version, manifest, content: pack(folder, "package", "paket.tar.gz") };
}

/** Gibt Archive und Pakete heraus. */
async function shop(files, tools) {
  const server = createServer((request, response) => {
    const path = decodeURIComponent(new URL(request.url, "http://x").pathname).slice(1);
    const tool = tools.find((t) => t.name === path);
    if (tool) {
      const dist = {
        tarball: `http://${request.headers.host}/${tool.name}.tgz`,
        integrity: `sha512-${createHash("sha512").update(tool.content).digest("base64")}`,
      };
      const versions = { [tool.version]: { ...tool.manifest, dist } };
      response.setHeader("Content-Type", "application/json");
      return response.end(JSON.stringify({ name: tool.name, "dist-tags": { latest: tool.version }, versions }));
    }
    const content = files[path] ?? tools.find((t) => `${t.name}.tgz` === path)?.content;
    if (!content) response.statusCode = 404;
    response.end(content);
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return { address: `http://127.0.0.1:${server.address().port}`, close: () => server.close() };
}

/** Ordner, in dem alles außer Git, Node.js und den Agenten zu finden ist. */
function searchPath(home) {
  if (windows) {
    const system = process.env.SystemRoot;
    return [join(system, "System32"), system, join(system, "System32", "WindowsPowerShell", "v1.0")].join(";");
  }
  const bin = join(home, "programme");
  mkdirSync(bin);
  for (const name of readdirSync("/usr/bin")) {
    if (!ABSENT.test(name)) symlinkSync(join("/usr/bin", name), join(bin, name));
  }
  return bin;
}

/** `online: false`: Kein Server antwortet. */
export async function emptyMachine({ online = true } = {}) {
  const home = realpathSync.native(mkdtempSync(join(tmpdir(), "devwerft-leer-")));
  const goods = join(home, "waren");
  mkdirSync(goods);
  const files = { [`node.${windows ? "zip" : "tar.gz"}`]: packNode(goods), ...(windows ? {} : { "git.tar.gz": packGit(goods) }) };
  const { close, address } = await shop(files, [
    packTool(goods, claude.package, claude.to, "claude"),
    packTool(goods, "ecc-universal", "2.2.0", "ecc"),
  ]);
  const from = online ? address : "http://127.0.0.1:9";
  const names = { ...files, ...(online || !windows ? {} : { "git.zip": Buffer.alloc(1) }) };
  const bundles = Object.entries(names).map(([file, content]) => ({
    tool: file.split(".")[0],
    version: file.startsWith("node") ? process.versions.node : gitVersion(),
    url: `${from}/${file}`,
    sha256: createHash("sha256").update(content).digest("hex"),
    size: content.length,
    unpacked: content.length * 3,
  }));
  const list = join(home, "archive.json");
  writeFileSync(list, JSON.stringify(bundles));
  return {
    home,
    /** Wohin DEVwerft installiert, wie in `toolbox/place.rs`. */
    tools: join(home, windows ? "AppData/Local/Programs/DEVwerft-Werkzeuge" : ".local/share/devwerft-werkzeuge"),
    env: {
      ...environment(home, searchPath(home)),
      ATTRAPPE_ABGEMELDET: "1",
      NO_UPDATE_NOTIFIER: "1",
      DEVWERFT_TOOLBOX_REHEARSAL: list,
      npm_config_registry: `${from}/`,
    },
    remove: () => {
      close();
      clear(home);
    },
  };
}
