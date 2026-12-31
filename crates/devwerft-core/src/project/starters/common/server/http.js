// Kleiner Webserver mit sicheren Voreinstellungen. Wer eine Adresse anlegt, muss an
// Anmeldung, fremde Seiten und zu große Anfragen nicht mehr denken.
import { createServer } from "node:http";
import { readFile, realpath } from "node:fs/promises";
import path from "node:path";

const MAX_BODY = 1024 * 1024;
const LOCAL = new Set(["localhost", "127.0.0.1", "[::1]"]);
const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".webmanifest": "application/manifest+json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".webp": "image/webp",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
};

/** Ein Fehler, dessen Text der Nutzer sehen darf. Alles andere bleibt im Protokoll. */
export class Problem extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

/** Eine Datei als Antwort. Nur Fotos öffnet der Browser selbst, alles andere speichert er. */
export class Content {
  constructor({ id, name, photo, content }) {
    Object.assign(this, { id, name, photo, content });
  }
}

/**
 * `folders` sind die Orte der Seite: Adresse → Ordner. Ist `whoIs` gesetzt, verlangt jede
 * Adresse eine Anmeldung, außer sie wird mit `{ open: true }` angelegt. `onFault` erfährt von
 * unerwarteten Fehlern und dem Muster der Adresse, `afterChange` läuft nach jeder Änderung.
 * Mit `{ upload: bytes }` nimmt eine Adresse eine Datei statt JSON an, `body` ist dann ihr Inhalt.
 */
export function createApp({ publicUrl = null, folders, whoIs = null, onFault = () => {}, afterChange = () => {} }) {
  const routes = [];
  const home = publicUrl ? new URL(publicUrl) : null;
  const add = (method) => (address, handler, { open = false, upload = 0 } = {}) => {
    routes.push({ method, parts: address.split("/"), handler, open, upload });
  };

  function knownHost(host) {
    if (home) return host === home.host;
    return LOCAL.has(host.replace(/:\d+$/, ""));
  }

  function find(method, parts) {
    let elsewhere = false;
    for (const route of routes) {
      const params = match(route.parts, parts);
      if (!params) continue;
      if (route.method === method) return { route, params };
      elsewhere = true;
    }
    if (elsewhere) throw new Problem(405, "Das geht an dieser Stelle nicht.");
    return null;
  }

  async function answer(request, response, at) {
    // Ein fremder Name zeigt auf diesen Rechner: Eine andere Seite versucht mitzulesen.
    if (!knownHost(request.headers.host ?? "")) throw new Problem(421, "Unbekannte Adresse.");
    const method = request.method === "HEAD" ? "GET" : request.method;
    if (method !== "GET") sameSite(request);
    const address = decode(new URL(request.url, "http://localhost").pathname);
    const found = find(method, address.split("/"));
    if (!found) {
      if (method !== "GET" || address.startsWith("/api/")) throw new Problem(404, "Das gibt es nicht.");
      return sendFile(folders, address, request, response);
    }
    at.route = `${method} ${found.route.parts.join("/")}`;
    const context = { request, params: found.params, status: 200, headers: {}, user: null };
    context.query = new URL(request.url, "http://localhost").searchParams;
    if (whoIs) {
      context.user = whoIs(request);
      if (!context.user && !found.route.open) throw new Problem(401, "Bitte melde dich an.");
    }
    context.body = method === "GET" ? null : await readBody(request, found.route.upload);
    // Bis alles da ist, kann das Konto abgemeldet oder gesperrt sein.
    if (context.user) context.user = whoIs(request);
    if (whoIs && !context.user && !found.route.open) throw new Problem(401, "Bitte melde dich an.");
    const result = await found.route.handler(context);
    if (method !== "GET") afterChange();
    for (const [name, value] of Object.entries(context.headers)) response.setHeader(name, value);
    if (result instanceof Content) return deliver(request, response, result);
    send(response, context.status, result ?? null);
  }

  const server = createServer((request, response) => {
    protect(response, home);
    const at = { route: null };
    answer(request, response, at).catch((error) => {
      if (!(error instanceof Problem)) {
        console.error(error);
        // Bricht der Besucher ab, liegt es nicht am Produkt.
        if (request.errored !== error) onFault(error, at.route);
      }
      if (response.headersSent) return response.destroy();
      const status = error instanceof Problem ? error.status : 500;
      const message = error instanceof Problem ? error.message : "Da ist etwas schiefgegangen.";
      // Der Rest einer abgelehnten Anfrage wird nicht mehr gelesen.
      if (!request.complete) response.setHeader("connection", "close");
      send(response, status, { error: message });
    });
  });

  return {
    get: add("GET"),
    post: add("POST"),
    put: add("PUT"),
    delete: add("DELETE"),
    listen: (port, host) =>
      new Promise((resolve, reject) => {
        server.once("error", reject);
        server.listen(port, host, () => resolve(`http://localhost:${server.address().port}`));
      }),
    close: () =>
      new Promise((resolve) => {
        server.close(resolve);
        server.closeAllConnections();
      }),
  };
}

function protect(response, home) {
  // Nur das Vorschaufenster von DEVwerft darf ein lokales Produkt einbetten.
  const frames = home
    ? "'none'"
    : "'self' tauri://localhost http://tauri.localhost https://tauri.localhost http://localhost:1420";
  response.setHeader(
    "content-security-policy",
    `default-src 'self'; img-src 'self' data: blob:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors ${frames}`,
  );
  response.setHeader("x-content-type-options", "nosniff");
  response.setHeader("referrer-policy", "same-origin");
  response.setHeader("cache-control", "no-cache");
  if (home) response.setHeader("strict-transport-security", "max-age=31536000");
}

/** Ändern darf nur die eigene Seite, sonst könnten fremde Seiten im Namen des Nutzers handeln. */
function sameSite(request) {
  const from = request.headers["sec-fetch-site"];
  const origin = request.headers.origin;
  const foreign = from ? !["same-origin", "none"].includes(from) : origin && hostOf(origin) !== request.headers.host;
  if (foreign) throw new Problem(403, "Diese Anfrage kam von einer anderen Seite.");
}

function hostOf(origin) {
  return URL.canParse(origin) ? new URL(origin).host : null;
}

function decode(address) {
  try {
    return decodeURIComponent(address);
  } catch {
    throw new Problem(400, "Diese Adresse ist ungültig.");
  }
}

function match(wanted, given) {
  if (wanted.length !== given.length) return null;
  const params = {};
  for (const [i, part] of wanted.entries()) {
    if (part.startsWith(":") && given[i]) params[part.slice(1)] = given[i];
    else if (part !== given[i]) return null;
  }
  return params;
}

async function readBody(request, upload) {
  const most = upload || MAX_BODY;
  const chunks = [];
  let size = 0;
  for await (const chunk of request) {
    size += chunk.length;
    if (size <= most) chunks.push(chunk);
    // Etwas zu Großes noch zu Ende annehmen: Ein Abbruch mittendrin kappt die
    // Verbindung, und statt der Meldung käme ein Netzwerkfehler an.
    else if (size > most + 10 * MAX_BODY) break;
  }
  if (size > most) throw new Problem(413, "Das ist zu groß.");
  // Formulare fremder Seiten können weder JSON noch diese Art von Datei schicken.
  if (upload) {
    if (request.headers["content-type"] !== "application/octet-stream") throw new Problem(415, "Erwartet wird eine Datei.");
    return Buffer.concat(chunks);
  }
  if (!size) return {};
  if (!/^application\/json\b/.test(request.headers["content-type"] ?? "")) {
    throw new Problem(415, "Erwartet wird JSON.");
  }
  try {
    const body = JSON.parse(Buffer.concat(chunks).toString("utf8"));
    if (body && typeof body === "object" && !Array.isArray(body)) return body;
  } catch {
    // Fällt in dieselbe Meldung.
  }
  throw new Problem(400, "Die Angaben sind unlesbar.");
}

function send(response, status, value) {
  response.statusCode = status;
  response.setHeader("content-type", "application/json; charset=utf-8");
  response.setHeader("cache-control", "no-store");
  response.end(JSON.stringify(value));
}

/**
 * Was Nutzer hochgeladen haben, darf im Browser nie als Seite laufen. Die Art kommt deshalb aus
 * dem geprüften Inhalt, und selbst eine untergeschobene Seite dürfte hier nichts ausführen.
 */
function deliver(request, response, { id, name, photo, content }) {
  response.setHeader("content-security-policy", "default-src 'none'; sandbox; frame-ancestors 'none'");
  response.setHeader("cross-origin-resource-policy", "same-origin");
  // Der Browser fragt jedes Mal nach, damit nach dem Abmelden nichts mehr zu sehen ist.
  response.setHeader("cache-control", "private, no-cache");
  response.setHeader("etag", `"${id}"`);
  if (request.headers["if-none-match"] === `"${id}"`) {
    response.statusCode = 304;
    return response.end();
  }
  const safe = encodeURIComponent(name).replaceAll(/['()*]/g, (c) => `%${c.charCodeAt(0).toString(16)}`);
  response.setHeader("content-type", photo ?? "application/octet-stream");
  response.setHeader("content-disposition", `${photo ? "inline" : "attachment"}; filename*=UTF-8''${safe}`);
  response.setHeader("content-length", content.length);
  response.end(request.method === "HEAD" ? undefined : content);
}

async function sendFile(folders, address, request, response) {
  const missing = new Problem(404, "Diese Seite gibt es nicht.");
  // Der genaueste Ort gewinnt, `/design/` also vor `/`.
  const [prefix, folder] = Object.entries(folders)
    .filter(([start]) => address.startsWith(start))
    .sort((a, b) => b[0].length - a[0].length)[0];
  const wanted = address.slice(prefix.length) || "index.html";
  const type = TYPES[path.extname(wanted)];
  if (!type || wanted.includes("\0") || wanted.split(/[/\\]/).some((part) => part.startsWith("."))) throw missing;
  try {
    const root = await realpath(folder);
    const file = await realpath(path.join(root, wanted));
    if (!file.startsWith(root + path.sep)) throw missing;
    const content = await readFile(file);
    response.setHeader("content-type", type);
    response.end(request.method === "HEAD" ? undefined : content);
  } catch {
    throw missing;
  }
}
