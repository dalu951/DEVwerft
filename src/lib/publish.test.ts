import { describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import {
  address,
  addressOpen,
  checkupLines,
  copiesText,
  copyLine,
  doubtText,
  draftable,
  draftEntries,
  emptyServer,
  emptyWebspace,
  exposureText,
  gapsWish,
  offlineHere,
  openGaps,
  outcomeText,
  progressText,
  publishApi,
  releaseLabel,
  repairWish,
  setbackText,
  setbackWish,
  sizeText,
  signUpText,
  strangerClear,
  targetFits,
  targetName,
  type Checkup,
  type CopyRow,
  type Draft,
  type Exposure,
  type Flaw,
  type Setback,
  type PublishState,
  type Review,
  type ServerStage,
  type StrangerReport,
  type Target,
} from "./publish";

const state = (over: Partial<PublishState> = {}): PublishState => ({
  target: { kind: "netlify", name: "rezepte", site_id: null },
  url: null,
  online: false,
  app: false,
  offline: null,
  hidden: false,
  releases: [],
  setback: null,
  newer: false,
  draft: null,
  draft_newer: false,
  can_draft: true,
  netlify_account: null,
  suggested_name: "rezepte",
  server: false,
  copies: { only_there: false, checked_at: null, newest: null, trouble: null },
  progress: null,
  review: null,
  ...over,
});

describe("Veröffentlichen", () => {
  it("nennt nur Lücken, die am gewählten Ort welche sind", () => {
    const link = (target: string, netlify_finds = false) => ({ page: "index.html", target, netlify_finds });
    const review: Pick<Review, "gaps" | "preview"> = {
      preview: { title: "Rezepte", description: null, picture: "page" },
      gaps: { links: [link("weg.html"), link("ueber", true)], no_language: true, no_not_found: true },
    };
    const there = openGaps(review, true);
    expect(there.links.map((l) => l.target)).toEqual(["weg.html"]);
    expect(there.small).toEqual(["description", "language", "notFound"]);
    expect(gapsWish(there).split("\n")).toHaveLength(5);
    expect(gapsWish(there)).toContain("- “weg.html” on the page index.html");

    const webspace = openGaps(review, false);
    expect(webspace.links).toHaveLength(2);
    expect(webspace.small).not.toContain("notFound");

    review.preview.description = "Kochen";
    review.gaps = { links: [], no_language: false, no_not_found: false };
    expect(openGaps(review, true)).toEqual({ links: [], small: [] });
    expect(gapsWish(openGaps(review, true))).toBe("");
  });

  it("verspricht ohne https nichts für unterwegs", () => {
    expect(offlineHere(state({ url: "https://a.de" }), "full")).toBe("full");
    expect(offlineHere(state(), "partly")).toBe("partly");
    expect(offlineHere(state({ url: "http://a.de" }), "full")).toBeNull();
  });

  it("zeigt die Adresse ohne Vorsatz und kennzeichnet Wünsche", () => {
    expect(address(state())).toBe("rezepte.netlify.app");
    expect(addressOpen(state())).toBe(true);
    const online = state({ url: "https://rezepte-1a.netlify.app" });
    expect(address(online)).toBe("rezepte-1a.netlify.app");
    expect(addressOpen(online)).toBe(false);
    expect(address(state({ target: null }))).toBe("");
  });

  it("bringt Produkte mit Datenbank nur auf den eigenen Server", () => {
    const own: Target = { kind: "server", host: "203.0.113.7", port: 22, user: "root", url: "https://a.de", fingerprint: "SHA256:x" };
    const space: Target = { kind: "webspace", ...emptyWebspace(), host: "ssh.a.de", folder: "htdocs" };
    expect(targetFits(state({ server: true, target: own }))).toBe(true);
    expect(targetFits(state({ server: true }))).toBe(false);
    expect(targetFits(state({ target: own }))).toBe(false);
    expect(targetFits(state())).toBe(true);
    expect(targetFits(state({ target: null }))).toBe(false);
    expect([own, space, state().target!].map(targetName)).toEqual(["203.0.113.7", "ssh.a.de, htdocs", "Netlify"]);
  });

  it("sagt, was auf dem Server fehlt oder im Weg ist", () => {
    const server = { host: "203.0.113.7", url: "https://a.de" };
    const good: Checkup = { system: "Debian 13", docker: "ready", can_install: true, busy: [], space_mb: 9000, enough_space: true, naming: "here", ready: true, entries: false };
    const lines = checkupLines(good, server);
    expect(lines.every((line) => line.ok)).toBe(true);
    expect(lines[0].text).toContain("Debian 13");
    const bad = checkupLines(
      { ...good, system: "", docker: "missing", can_install: false, busy: [{ port: 80, by: "nginx" }, { port: 443, by: null }], enough_space: false, naming: "missing" },
      server,
    );
    expect(bad.filter((line) => line.ok)).toHaveLength(1);
    const text = bad.map((line) => line.text).join("\n");
    for (const word of ["203.0.113.7", "Debian, Ubuntu", "nginx", "443", "too little space", "a.de does not exist yet"]) expect(text).toContain(word);
  });

  it("sagt, ob die Kopien der Einträge aktuell sind", () => {
    const day = 86_400;
    const now = 100 * day;
    const news = (checked_at: number | null, newest: number | null, trouble: string | null = null) => ({ only_there: false, checked_at, newest, trouble });
    expect(copiesText(news(null, null), true, now).ok).toBe(true);
    expect(copiesText(news(now, now - day / 2), true, now)).toEqual({ ok: true, text: "The latest checked copy: 12 h ago." });
    const late = copiesText(news(now, now - 5 * day), true, now);
    expect([late.ok, late.text.includes("Publish your product again")]).toEqual([false, true]);
    // War nur dieser Rechner lange aus, ist auf dem Server nichts versäumt. Offline entsteht nichts Neues.
    expect(copiesText(news(now - 30 * day, now - 30.5 * day), true, now).ok).toBe(true);
    expect(copiesText(news(now, now - 5 * day), false, now).ok).toBe(true);
    const trouble = copiesText(news(now, now, "Auf dem Server ist zu wenig Platz für eine Kopie."), true, now);
    expect([trouble.ok, trouble.text.includes("too little space")]).toEqual([false, true]);
  });

  it("nennt zu jeder Kopie, was sie ist und wo sie liegt", () => {
    const row: CopyRow = { at: 1, kind: "daily", entries: 1, bytes: 5, there: "1", here: "2" };
    expect(copyLine(row)).toBe("1 entry · on the server and on this computer");
    expect(copyLine({ ...row, there: null })).toBe("1 entry · on this computer");
    expect(copyLine({ ...row, kind: "before", entries: null, here: null })).toBe("State before bringing one back · on the server");
  });

  it("begleitet jeden Schritt auf dem Server", () => {
    const stages: ServerStage[] = ["checking", "sending", "building", "bringing", "trying", "securing", "starting"];
    const texts = stages.map((stage) => progressText({ step: "server", stage }));
    expect(new Set(texts).size).toBe(stages.length);
    expect(texts.join()).not.toContain("publish.now");
  });

  it("spricht mit dem Server über eigene Befehle", async () => {
    await publishApi.greetServer("a.de", 22);
    expect(invoke).toHaveBeenLastCalledWith("server_greet", { host: "a.de", port: 22 });
    await publishApi.connectServer("/p", emptyServer(), "x");
    expect(invoke.mock.lastCall?.[1].target.user).toBe("root");
    for (const [call, name] of [[publishApi.checkServer, "server_check"], [publishApi.setUpServer, "server_set_up"], [publishApi.inviteServer, "server_invite"]] as const) {
      await call("/p");
      expect(invoke).toHaveBeenLastCalledWith(name, { project: "/p" });
    }
  });

  it("nennt Größen verständlich", () => {
    expect(sizeText(0, "de")).toBe("0,1 KB");
    expect(sizeText(1536, "de")).toBe("1,5 KB");
    expect(sizeText(25 * 1024 * 1024, "en")).toBe("25 MB");
  });

  it("beschreibt jeden Schritt anders", () => {
    const texts = [
      progressText({ step: "preparing" }),
      progressText({ step: "taking-offline" }),
      progressText({ step: "checking-old" }),
      progressText({ step: "checking-new" }),
      progressText({ step: "returning" }),
      progressText({ step: "checking-draft" }),
      progressText({ step: "withdrawing" }),
      progressText({ step: "uploading", done: 0, total: 0 }),
      progressText({ step: "uploading", done: 2, total: 5 }),
      progressText({ step: "uploading", done: 5, total: 5 }),
    ];
    expect(new Set(texts).size).toBe(10);
    expect(texts[8]).toContain("2");
  });

  it("benennt frühere Fassungen nach dem gesicherten Schritt", () => {
    expect(releaseLabel("abcdef123", [{ commit: "abcdef123", label: "Suche" }])).toBe("Suche");
    expect(releaseLabel("abcdef123", [{ commit: "abcdef123", label: "Suche", name: "Sommerfest" }])).toBe("Sommerfest");
    expect(releaseLabel("abcdef123", [])).toContain("abcdef1");
  });

  it("überträgt nur mit der Kennung des bestätigten Stands", async () => {
    await publishApi.go("/p", 7, false, true, false, true);
    expect(invoke).toHaveBeenLastCalledWith("publish_go", { project: "/p", id: 7, replace: false, acceptOpen: true, stay: false, hidden: true, begin: null });
    await publishApi.go("/p", 7, false, true, false, true, "mine");
    expect(invoke.mock.lastCall?.[1].begin).toBe("mine");
    await publishApi.prepare("/p");
    expect(invoke).toHaveBeenLastCalledWith("publish_prepare", { project: "/p", commit: null, folder: false });
    await publishApi.connectWebspace("/p", emptyWebspace(), "x");
    expect(invoke.mock.lastCall?.[1].target.port).toBe(22);
  });

  it("ruft für jede Handlung genau den passenden Befehl auf", async () => {
    const calls: [() => Promise<unknown>, string, object?][] = [
      [() => publishApi.get("/p"), "publish_get", { project: "/p" }],
      [() => publishApi.netlifyLogin("k"), "publish_netlify_login", { token: "k" }],
      [() => publishApi.netlifyLogout(), "publish_netlify_logout"],
      [() => publishApi.netlifyHelp(), "publish_netlify_help"],
      [() => publishApi.chooseNetlify("/p", "n"), "publish_choose_netlify", { project: "/p", name: "n" }],
      [() => publishApi.cancel("/p"), "publish_cancel", { project: "/p" }],
      [() => publishApi.discard("/p"), "publish_discard", { project: "/p" }],
      [() => publishApi.look("/p", 3), "publish_look", { project: "/p", id: 3 }],
      [() => publishApi.picture("/p", 3), "publish_picture", { project: "/p", id: 3 }],
      [() => publishApi.export("/p", 3, "/o", false, false), "publish_export", { project: "/p", id: 3, folder: "/o", acceptOpen: false, hidden: false }],
      [() => publishApi.offline("/p"), "publish_offline", { project: "/p" }],
      [() => publishApi.forget("/p"), "publish_forget", { project: "/p" }],
      [() => publishApi.copies("/p"), "server_copies", { project: "/p" }],
      [() => publishApi.restoreCopy("/p", "7", true), "server_copy_restore", { project: "/p", id: "7", there: true }],
      [() => publishApi.copiesHere("/p", false), "server_copies_here", { project: "/p", on: false }],
      [() => publishApi.clearCopies("/p"), "server_copies_clear", { project: "/p" }],
      [() => publishApi.open("/p"), "publish_open", { project: "/p", draft: false }],
    ];
    for (const [call, ...expected] of calls) {
      await call();
      expect(invoke.mock.lastCall).toEqual(expected);
    }
  });
});

describe("Online nachsehen", () => {
  it("sagt zu jedem Ausgang etwas anderes", () => {
    const outcomes: Parameters<typeof outcomeText>[0][] = [
      { result: "fine", feature: null },
      { result: "fine", feature: "Suchen" },
      { result: "incomplete" },
      ...(["silent", "elsewhere", "old", "unsure"] as const).map((doubt) => ({ result: "unclear", doubt }) as const),
    ];
    const texts = outcomes.map(outcomeText);
    expect(new Set(texts).size).toBe(texts.length);
    expect(texts[1]).toContain("Suchen");
    expect(texts.join()).not.toContain("publish.");
  });

  it("nennt Grund und Verbleib, und der Wunsch nennt den Grund", () => {
    const flaws: Flaw[] = [
      { flaw: "status", status: 503 },
      { flaw: "missing", file: "app.js" },
      { flaw: "blank" },
      { flaw: "route", feature: "Zählen", step: 2, kind: "not-shown", what: "Stand 1" },
    ];
    const setback = (flaw: Flaw, kept: Setback["kept"] = null): Setback => ({ ...flaw, at: 1, commit: "a", kept });
    const texts = flaws.map((flaw) => setbackText(setback(flaw)));
    for (const [i, part] of ["503", "app.js", "empty", "Stand 1"].entries()) {
      expect(texts[i]).toContain(part);
      expect(setbackWish(setback(flaws[i]))).toContain(part);
    }
    const kept = [
      ...(["first", "shaky", "no-way-back", "chosen"] as const).map((why) => ({ why })),
      { why: "failed", message: "weg" } as const,
    ].map((k) => setbackText(setback(flaws[2], k)));
    expect(new Set([...kept, texts[2]]).size).toBe(6);
    expect(kept[4]).toContain("weg");
    expect([...texts, ...kept].join()).not.toContain("publish.");
  });
});

describe("Entwurf", () => {
  const review = (over: Partial<Review> = {}) => ({ server: false, draft: false, rooted: false, ...over }) as Review;
  const webspace = { kind: "webspace", ...emptyWebspace() } as const;

  it("bietet ihn nur an, wo er läuft", () => {
    expect(draftable(state(), review())).toBe("yes");
    expect(draftable(state(), review({ rooted: true }))).toBe("yes");
    expect(draftable(state({ target: webspace }), review({ rooted: true }))).toBe("rooted");
    expect(draftable(state({ target: webspace }), review())).toBe("yes");
    expect(draftable(state({ can_draft: false }), review())).toBe("no");
    expect(draftable(state(), review({ draft: true }))).toBe("no");
    expect(draftable(state(), review({ server: true }))).toBe("no");
  });

  it("warnt, wenn der Entwurf echte Einträge ändert", () => {
    const draft = (entries: Draft["entries"]) => ({ entries }) as Draft;
    expect(draftEntries(state({ online: true }), draft("own"))).toBeNull();
    expect(draftEntries(state(), draft("browser"))).toBeNull();
    expect(draftEntries(state({ online: true }), draft("browser"))).toContain("page");
    expect(draftEntries(state(), draft("everyone"))).toContain("everywhere");
  });

  it("öffnet und zeigt wahlweise den Entwurf", async () => {
    invoke.mockReset().mockResolvedValue(undefined);
    await publishApi.show("/p", 3, true);
    await publishApi.adopt("/p");
    await publishApi.withdraw("/p");
    await publishApi.open("/p", true);
    await publishApi.qr("/p", true);
    expect(invoke.mock.calls).toEqual([
      ["publish_show", { project: "/p", id: 3, acceptOpen: true }],
      ["publish_adopt", { project: "/p" }],
      ["publish_withdraw", { project: "/p" }],
      ["publish_open", { project: "/p", draft: true }],
      ["publish_qr", { project: "/p", draft: true }],
    ]);
  });
});

describe("Fremdenblick", () => {
  const notes: Exposure = { place: "table", name: "notes", audience: "everyone", change: false, seen: false, fields: [] };
  const report = (over: Partial<StrangerReport> = {}): StrangerReport => ({
    exposures: [],
    doubts: [],
    shared: true,
    checked: 1,
    remote: null,
    visited: false,
    no_second_user: false,
    only_here: false,
    grouped: false,
    open_sign_up: null,
    ...over,
  });

  it("sagt nur nach der Probe, dass neue Konten eine Einladung brauchen", () => {
    const open = signUpText(report({ open_sign_up: true }));
    expect(signUpText(report())).toBe(open);
    expect(signUpText(report({ open_sign_up: false }))).not.toBe(open);
  });

  it("verlangt bei Funden und bei Zweifeln eine Bestätigung", () => {
    expect(strangerClear(report())).toBe(true);
    expect(strangerClear(report({ exposures: [notes] }))).toBe(false);
    expect(strangerClear(report({ doubts: [{ doubt: "rules" }] }))).toBe(false);
  });

  it("beschreibt jeden Fund anders und nennt gesehene Felder", () => {
    const places: Exposure["place"][] = ["table", "uploads", "address", "file"];
    const texts = [
      ...places.map((place) => exposureText({ ...notes, place })),
      exposureText({ ...notes, change: true }),
      exposureText({ ...notes, audience: "members" }),
      exposureText({ ...notes, audience: "members", change: true }),
      exposureText({ ...notes, audience: "writers", change: true }),
      exposureText({ ...notes, audience: "readers", change: true }),
      exposureText({ ...notes, seen: true, fields: ["name", "email"] }),
    ];
    expect(new Set(texts).size).toBe(texts.length);
    expect(texts.join()).not.toContain("publish.stranger");
    expect(texts.at(-1)).toContain("name, email");
  });

  it("gibt dem Agenten Funde und Zweifel mit, aber nicht den schlafenden Server", () => {
    const service = { doubt: "service", name: "PocketBase" } as const;
    const wish = repairWish(report({ exposures: [notes], doubts: [service, { doubt: "server" }] }));
    expect(doubtText({ doubt: "untried", name: "lists" })).toContain("lists");
    expect(wish).toContain(exposureText(notes));
    expect(wish).toContain(doubtText(service));
    expect(wish).not.toContain(doubtText({ doubt: "server" }));
  });
});
