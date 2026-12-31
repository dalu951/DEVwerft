// Startet die App für einen Test mit leerer Datenbank auf einem freien Port.
import { mkdtemp, rm } from "node:fs/promises";
import http from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { startApp } from "../server/app.js";

export async function withApp(work, config = {}) {
  const dataDir = await mkdtemp(path.join(tmpdir(), "app-test-"));
  let app = await startApp({ port: 0, host: "127.0.0.1", dataDir, ...config });
  const tools = {
    dataDir,
    get url() {
      return app.url;
    },
    async restart() {
      await app.close();
      app = await startApp({ port: 0, host: "127.0.0.1", dataDir, ...config });
    },
  };
  try {
    await work(tools);
  } finally {
    await app.close();
    await rm(dataDir, { recursive: true, force: true });
  }
}

/** Ein Besucher mit eigenem Cookie, wie ein eigener Browser. */
export function visitor(app) {
  let cookie = "";
  const ask = async (method, address, body, headers = {}) => {
    const response = await fetch(app.url + address, {
      method,
      headers: { ...(body ? { "content-type": "application/json" } : {}), ...(cookie ? { cookie } : {}), ...headers },
      body: body ? JSON.stringify(body) : undefined,
    });
    const set = response.headers.get("set-cookie");
    if (set) cookie = set.split(";")[0];
    const text = await response.text();
    const json = response.headers.get("content-type")?.includes("json");
    return { status: response.status, headers: response.headers, body: json ? JSON.parse(text) : text };
  };
  return Object.assign(ask, { cookie: () => cookie });
}

/** Fragt mit frei gewähltem Host, das erlaubt `fetch` nicht. */
export function withHost(app, address, host, headers = {}) {
  return new Promise((resolve, reject) => {
    const { hostname, port } = new URL(app.url);
    http.get({ hostname, port, path: address, headers: { host, ...headers } }, (response) => {
      response.resume();
      response.on("end", () => resolve(response));
    }).on("error", reject);
  });
}
