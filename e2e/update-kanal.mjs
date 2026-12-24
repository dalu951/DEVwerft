// Stellt für einen Durchlauf die Adresse nach, unter der DEVwerft nach Updates sucht (ADR-0105).
// Die alte Fassung bleibt dafür, wie sie veröffentlicht wurde: Sie glaubt, mit github.com zu
// sprechen, landet über HTTPS_PROXY aber hier. Der echte Kanal erfährt davon nichts.
import { execFileSync } from "node:child_process";
import { createReadStream, existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer as createProxy } from "node:http";
import { createServer } from "node:https";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const HOST = "github.com";
const AUTHORITY = "DEVwerft Update-Probe";
const windows = process.platform === "win32";

/** Zertifikat für github.com von einer eigenen Stelle, der nur dieser Durchlauf glaubt. */
function certificate(folder) {
  const at = (name) => join(folder, name);
  writeFileSync(
    at("stelle.cnf"),
    `[req]\nprompt=no\ndistinguished_name=name\nx509_extensions=ca\n[name]\nCN=${AUTHORITY}\n[ca]\nbasicConstraints=critical,CA:true\nkeyUsage=critical,keyCertSign,cRLSign\nsubjectKeyIdentifier=hash\n`,
  );
  writeFileSync(
    at("seite.cnf"),
    `[req]\nprompt=no\ndistinguished_name=name\n[name]\nCN=${HOST}\n[seite]\nbasicConstraints=critical,CA:false\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:${HOST}\nauthorityKeyIdentifier=keyid\n`,
  );
  const openssl = (...args) => execFileSync("openssl", args, { cwd: folder, stdio: ["ignore", "ignore", "pipe"] });
  const key = ["-newkey", "rsa:2048", "-nodes", "-sha256"];
  openssl("req", "-x509", ...key, "-days", "2", "-config", "stelle.cnf", "-keyout", "stelle.key", "-out", "stelle.pem");
  openssl("req", ...key, "-config", "seite.cnf", "-keyout", "seite.key", "-out", "seite.csr");
  openssl("x509", "-req", "-sha256", "-days", "2", "-in", "seite.csr", "-CA", "stelle.pem", "-CAkey", "stelle.key", "-CAcreateserial", "-extfile", "seite.cnf", "-extensions", "seite", "-out", "seite.pem");
  return { authority: at("stelle.pem"), key: readFileSync(at("seite.key")), cert: readFileSync(at("seite.pem")) };
}

const listening = (server) => new Promise((done, fail) => server.once("error", fail).listen(0, "127.0.0.1", () => done(server.address().port)));

/** Bietet die Pakete und die `latest.json` aus `packages` als neueste Fassung an. */
export async function channel(packages) {
  const folder = mkdtempSync(join(tmpdir(), "devwerft-kanal-"));
  const { authority, key, cert } = certificate(folder);
  /** Was die App abgeholt hat. */
  const served = [];
  const page = createServer({ key, cert }, (request, answer) => {
    const { pathname } = new URL(request.url, `https://${HOST}`);
    const name = decodeURIComponent(basename(pathname));
    const file = join(packages, name);
    const known = /\/releases\/(latest\/download|download\/[^/]+)\/[^/]+$/.test(pathname) && existsSync(file);
    if (!known) return void answer.writeHead(404).end();
    served.push(name);
    answer.writeHead(200, { "content-length": statSync(file).size });
    createReadStream(file).pipe(answer);
  });
  const port = await listening(page);
  const proxy = createProxy((_, answer) => answer.writeHead(403).end());
  proxy.on("connect", (request, socket) => {
    socket.on("error", () => {});
    // Alles andere bleibt draußen, der Durchlauf geht nicht ins Netz.
    if (request.url !== `${HOST}:443`) return void socket.end("HTTP/1.1 403 Forbidden\r\n\r\n");
    const inside = connect(port, "127.0.0.1", () => {
      socket.write("HTTP/1.1 200 Connection Established\r\n\r\n");
      inside.pipe(socket).pipe(inside);
    });
    inside.on("error", () => socket.destroy());
  });
  const address = `http://127.0.0.1:${await listening(proxy)}`;

  if (windows) {
    // Windows liest nur seinen eigenen Zertifikatsspeicher. Den ändern wir nur auf Wegwerf-Rechnern.
    if (!process.env.GITHUB_ACTIONS) throw new Error("Unter Windows nur in der CI, weil der Zertifikatsspeicher geändert wird");
    execFileSync("certutil", ["-f", "-addstore", "Root", authority]);
  }
  return {
    served,
    /** Umgebung für die alte App. */
    env(base) {
      const env = Object.fromEntries(Object.entries(base).filter(([name]) => !/^(no_proxy|all_proxy|https?_proxy|ssl_cert_\w+)$/i.test(name)));
      return { ...env, HTTPS_PROXY: address, SSL_CERT_FILE: authority };
    },
    close() {
      if (windows) execFileSync("certutil", ["-delstore", "Root", AUTHORITY]);
      for (const server of [page, proxy]) {
        server.close();
        server.closeAllConnections();
      }
      rmSync(folder, { recursive: true, force: true });
    },
  };
}
