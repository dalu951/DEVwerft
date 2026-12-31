// Von DEVwerft ergänzt: öffnet diese Seite nach dem ersten Besuch auch ohne Internet.
// Added by DEVwerft: opens this page without internet after the first visit.
(() => {
  // Dieselbe Datei meldet sich auf der Seite an und läuft dann im Hintergrund.
  if (typeof document !== "undefined") {
    const own = document.currentScript;
    if (!own || !navigator.serviceWorker) return;
    const start = () => navigator.serviceWorker.register(own.src).catch(() => {});
    if (document.readyState === "complete") start();
    else addEventListener("load", start);
    return;
  }

  /** Pfad und Prüfsumme jeder Datei, die ohne Netz bereitliegt. */
  const FILES = new Map([]/*FILES*/);
  const START = "index.html";
  const OWN = self.location.pathname.split("/").pop();
  /** So lange darf ein schlechtes Netz die Seite aufhalten. */
  const PATIENCE = 3000;
  const AT_ONCE = 6;

  const scope = self.registration.scope;
  const store = `devwerft-offline:${scope}`;
  /** Seiten, die aus dem Vorrat kamen. Ihre Bausteine kommen auch von dort. */
  const fromStore = new Set();

  const address = (path) => scope + path.split("/").map(encodeURIComponent).join("/");
  // Mit Prüfsumme: Alte und neue Fassung liegen nebeneinander, Gleiches nur einmal.
  const key = (path) => `${address(path)}?${FILES.get(path)}`;

  async function stored(path) {
    // Angemeldet ist diese Datei schon, auf sie soll die Seite nicht warten.
    if (path === OWN) return new Response("", { headers: { "Content-Type": "text/javascript" } });
    if (!FILES.has(path)) return undefined;
    return (await caches.open(store)).match(key(path));
  }

  function find(url) {
    let path;
    try {
      path = decodeURIComponent(url.pathname.slice(new URL(scope).pathname.length));
    } catch {
      return undefined;
    }
    const folder = path.replace(/\/$/, "");
    return [path, folder ? `${folder}/${START}` : START, `${folder}.html`].find((p) => FILES.has(p));
  }

  async function keep(cache, path) {
    if (await cache.match(key(path))) return;
    // Manche Anbieter leiten von index.html auf den Ordner um.
    const from = address(path.replace(/(^|\/)index\.html$/, "$1"));
    const answer = await fetch(from, { cache: "no-cache" });
    if (!answer.ok) {
      if (path === START || answer.status >= 500) throw new Error(`${answer.status} ${path}`);
      return;
    }
    const headers = new Headers(answer.headers);
    headers.delete("Vary");
    // Neu verpackt, denn umgeleitete Antworten nimmt der Browser für Seiten nicht an.
    await cache.put(key(path), new Response(await answer.blob(), { headers }));
  }

  self.addEventListener("install", (event) => {
    const work = async () => {
      const cache = await caches.open(store);
      const left = [...FILES.keys()];
      const next = async () => {
        for (let path = left.shift(); path !== undefined; path = left.shift()) await keep(cache, path);
      };
      await Promise.all(Array.from({ length: AT_ONCE }, next));
      await self.skipWaiting();
    };
    event.waitUntil(work());
  });

  self.addEventListener("activate", (event) => {
    const work = async () => {
      const cache = await caches.open(store);
      const current = new Set([...FILES.keys()].map(key));
      const old = (await cache.keys()).filter((request) => !current.has(request.url));
      await Promise.all(old.map((request) => cache.delete(request)));
      await self.clients.claim();
    };
    event.waitUntil(work());
  });

  /** Ist die Seite offline genommen, gibt es diese Datei nicht mehr. Dann räumt sie sich weg. */
  async function leaveIfGone() {
    const answer = await fetch(self.location.href, { method: "HEAD", cache: "no-store", redirect: "manual" });
    const page = answer.ok && /html/i.test(answer.headers.get("Content-Type") ?? "");
    if (!page && ![401, 403, 404, 410].includes(answer.status)) return;
    await caches.delete(store);
    await self.registration.unregister();
  }

  // Immer nachfragen, ob es Neueres gibt: Sonst träfe eine neue Seite auf alte Bausteine.
  const ask = (request) => fetch(request, { cache: "no-cache" });

  async function page(event, live, path) {
    const saved = path && (await stored(path));
    if (!saved) {
      try {
        return await live;
      } catch (error) {
        if (event.request.destination !== "document" || path === START || !(await stored(START))) throw error;
        return Response.redirect(scope);
      }
    }
    const late = new Promise((done) => setTimeout(done, PATIENCE));
    const answer = await Promise.race([live.catch(() => undefined), late]);
    if (answer) return answer;
    fromStore.add(event.resultingClientId);
    return saved;
  }

  async function part(event, path) {
    const { request, clientId } = event;
    const range = request.headers.get("Range");
    if (fromStore.has(clientId)) {
      const saved = await stored(path);
      if (saved) return piece(saved, range);
    }
    try {
      return await ask(request);
    } catch (error) {
      const saved = await stored(path);
      if (!saved) throw error;
      return piece(saved, range);
    }
  }

  /** Safari spielt Töne und Filme nur in Stücken ab. */
  async function piece(saved, range) {
    const wanted = /^bytes=(\d*)-(\d*)$/.exec(range ?? "");
    if (!wanted || (!wanted[1] && !wanted[2])) return saved;
    const whole = await saved.blob();
    const from = wanted[1] ? Number(wanted[1]) : Math.max(whole.size - Number(wanted[2]), 0);
    const to = wanted[1] && wanted[2] ? Math.min(Number(wanted[2]) + 1, whole.size) : whole.size;
    if (from >= to) return new Response(null, { status: 416, headers: { "Content-Range": `bytes */${whole.size}` } });
    const headers = new Headers(saved.headers);
    headers.set("Content-Range", `bytes ${from}-${to - 1}/${whole.size}`);
    headers.set("Content-Length", String(to - from));
    return new Response(whole.slice(from, to), { status: 206, headers });
  }

  self.addEventListener("fetch", (event) => {
    const { request } = event;
    const url = new URL(request.url);
    if (request.method !== "GET" || !(url.origin + url.pathname).startsWith(scope)) return;
    const path = find(url);
    if (request.mode === "navigate") {
      const live = ask(request);
      event.waitUntil(live.then(leaveIfGone).catch(() => {}));
      event.respondWith(page(event, live, path));
    } else if (path || url.pathname === self.location.pathname) {
      event.respondWith(part(event, path ?? OWN));
    }
  });
})();
