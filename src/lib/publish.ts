// Veröffentlichen (ADR-0044). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/publish und src-tauri/src/commands/publish.rs.
import type { Licenses } from "#lib/licenses";
import { ago } from "#lib/ideas";
import { failureText, type TrialFailure } from "#lib/trial";
import { invoke } from "#lib/tauri";
import { said, t } from "#lib/i18n/index.svelte";
import { stateName, type Savepoint } from "#lib/journey";

export interface WebspaceTarget {
  host: string;
  port: number;
  user: string;
  folder: string;
  url: string;
  fingerprint: string | null;
}

/** Der eigene Server für Produkte mit Datenbank (ADR-0163). */
export interface ServerTarget {
  host: string;
  port: number;
  user: string;
  url: string;
  /** Vom Menschen beim ersten Mal bestätigt. */
  fingerprint: string;
}

export type Target =
  | { kind: "netlify"; name: string; site_id: string | null }
  | ({ kind: "webspace" } & WebspaceTarget)
  | ({ kind: "server" } & ServerTarget);

/** Was auf dem Server zu finden ist, bevor sich dort etwas ändert. */
export interface Checkup {
  system: string;
  docker: "missing" | "stopped" | "outdated" | "ready";
  can_install: boolean;
  busy: { port: number; by: string | null }[];
  space_mb: number;
  enough_space: boolean;
  naming: "here" | "elsewhere" | "missing";
  ready: boolean;
  /** Dort liegen schon Einträge zu diesem Produkt. */
  entries: boolean;
}

/** Womit das Produkt auf einem Server ohne Einträge beginnt (ADR-0165). */
export type Begin = "empty" | "mine" | "copy";

/** Was sich dorthin mitnehmen lässt. */
export interface Luggage {
  mine: number | null;
  copy: { at: number; entries: number | null } | null;
}

/** Wie es um die Kopien der Einträge steht, Stand vom letzten Verbinden. */
export interface CopyNews {
  only_there: boolean;
  checked_at: number | null;
  newest: number | null;
  trouble: string | null;
}

/** Eine Kopie. Liegt dieselbe an beiden Orten, steht sie einmal da. */
export interface CopyRow {
  at: number;
  kind: "daily" | "before" | "brought";
  entries: number | null;
  bytes: number;
  /** Kennung auf dem Server. */
  there: string | null;
  /** Kennung auf diesem Rechner. */
  here: string | null;
}

export interface CopyList {
  rows: CopyRow[];
  unreachable: string | null;
}

export type ServerStage = "checking" | "sending" | "building" | "bringing" | "trying" | "securing" | "starting";

export type Progress =
  | { step: "preparing" | "checking-old" | "checking-new" | "returning" | "checking-draft" | "withdrawing" | "taking-offline" | "restoring" }
  | { step: "uploading"; done: number; total: number }
  | { step: "server"; stage: ServerStage };

/** Etwas, an das Fremde herankommen (ADR-0053). */
export interface Exposure {
  place: "table" | "uploads" | "address" | "file";
  name: string;
  audience: "everyone" | "members" | "writers" | "readers";
  change: boolean;
  seen: boolean;
  fields: string[];
}

export type Doubt =
  | { doubt: "rules" | "server" }
  | { doubt: "table"; name: string }
  | { doubt: "untried"; name: string }
  | { doubt: "service"; name: string };

export interface StrangerReport {
  exposures: Exposure[];
  doubts: Doubt[];
  shared: boolean;
  checked: number;
  remote: string | null;
  visited: boolean;
  no_second_user: boolean;
  only_here: boolean;
  /** Ein Testkonto derselben Gruppe sah einen geteilten Eintrag (ADR-0108). */
  grouped: boolean;
  /** Kann sich jeder ein Konto anlegen? `null`, wenn es niemand ausprobiert hat. */
  open_sign_up: boolean | null;
}

/** Was ohne Internet von der Seite übrig bleibt (ADR-0119). `null`: nichts, oder das Produkt sorgt selbst dafür. */
export type Offline = "full" | "partly" | null;

/** Was beim Teilen des Links erscheint (ADR-0158). */
export interface Preview {
  title: string;
  description: string | null;
  /** `own`: Das Produkt nennt selbst ein Bild. */
  picture: "none" | "own" | "page" | "icon";
}

/** Ein Verweis auf etwas Eigenes, das es nicht gibt. */
export interface DeadLink {
  page: string;
  target: string;
  /** Netlify findet das Ziel trotzdem. */
  netlify_finds: boolean;
}

export interface Gaps {
  links: DeadLink[];
  no_language: boolean;
  no_not_found: boolean;
}

export interface Review {
  id: number;
  commit: string;
  files: number;
  bytes: number;
  needs_server: boolean;
  /** Geht nur als Paket für den eigenen Server hinaus (ADR-0064). */
  server: boolean;
  no_legal: boolean;
  offline: Offline;
  conflicts: string[];
  stranger: StrangerReport;
  /** Lizenzen der verwendeten Pakete, nur als Hinweis (ADR-0131). */
  licenses: Licenses;
  preview: Preview;
  gaps: Gaps;
  /** Das sind die Dateien des Entwurfs, kein neuer Bau (ADR-0151). */
  draft: boolean;
  /** Liefe in einem Unterordner nicht, also auf dem Webspace nicht als Entwurf. */
  rooted: boolean;
  /** Auf dem Server gibt es noch keine Einträge, und diese könnten mit. */
  luggage: Luggage | null;
}

export type Obstacle =
  | { reason: "no-page" | "needs-server" | "needs-login" | "too-big" }
  | { reason: "build"; output: string }
  | { reason: "secrets"; files: string[] };

export type Prepared = { result: "ready"; review: Review } | { result: "blocked"; obstacle: Obstacle };

/** Wie das Veröffentlichen ausging (ADR-0136). Einzelheiten zu `setback` stehen im Zustand. */
export type Outcome =
  | { result: "fine"; feature: string | null }
  | { result: "incomplete" }
  | { result: "setback" }
  | { result: "unclear"; doubt: "silent" | "elsewhere" | "old" | "unsure" };

export type Flaw =
  | { flaw: "status"; status: number }
  | { flaw: "missing"; file: string }
  | { flaw: "blank" }
  | ({ flaw: "route"; feature: string } & Omit<TrialFailure, "detail">);

/** Eine Fassung, die online nicht funktionierte. `kept: null`: Die vorige ist wieder da. */
export type Setback = Flaw & {
  at: number;
  commit: string;
  kept: { why: "first" | "shaky" | "no-way-back" | "chosen" } | { why: "failed"; message: string } | null;
};

/** Eine Fassung, die nur sieht, wer den Link hat (ADR-0151). */
export interface Draft {
  at: number;
  commit: string;
  url: string | null;
  /** Ganz übertragen. Sonst brach es ab. */
  ready: boolean;
  checked: boolean;
  flaw: Flaw | null;
  /** Wessen Einträge jemand ändert, der ihn ausprobiert. */
  entries: "own" | "browser" | "everyone";
}

export interface PublishState {
  target: Target | null;
  url: string | null;
  online: boolean;
  /** Bringt Name und Symbol für den Startbildschirm mit (ADR-0109). */
  app: boolean;
  offline: Offline;
  /** Suchmaschinen sind gebeten, sie nicht aufzunehmen. */
  hidden: boolean;
  releases: { at: number; commit: string }[];
  setback: Setback | null;
  newer: boolean;
  draft: Draft | null;
  /** Das Produkt hat sich seit dem Entwurf verändert. */
  draft_newer: boolean;
  can_draft: boolean;
  netlify_account: string | null;
  suggested_name: string;
  /** Das Produkt hat einen eigenen Server und geht nur als Paket hinaus. */
  server: boolean;
  /** Kopien der Einträge auf dem eigenen Server (ADR-0165). */
  copies: CopyNews;
  progress: Progress | null;
  review: Review | null;
}

export const publishApi = {
  get: (project: string) => invoke<PublishState>("publish_get", { project }),
  netlifyLogin: (token: string) => invoke<string>("publish_netlify_login", { token }),
  netlifyLogout: () => invoke<void>("publish_netlify_logout"),
  netlifyHelp: () => invoke<void>("publish_netlify_help"),
  chooseNetlify: (project: string, name: string) => invoke<PublishState>("publish_choose_netlify", { project, name }),
  connectWebspace: (project: string, target: WebspaceTarget, password: string) =>
    invoke<PublishState>("publish_connect_webspace", { project, target, password }),
  /** Womit sich der Server ausweist. Das Passwort bleibt dabei auf dem Rechner. */
  greetServer: (host: string, port: number) => invoke<string>("server_greet", { host, port }),
  connectServer: (project: string, target: ServerTarget, password: string) =>
    invoke<{ view: PublishState; checkup: Checkup }>("server_connect", { project, target, password }),
  checkServer: (project: string) => invoke<Checkup>("server_check", { project }),
  setUpServer: (project: string) => invoke<Checkup>("server_set_up", { project }),
  /** Der Link für das erste Konto auf dem Server. */
  inviteServer: (project: string) => invoke<string>("server_invite", { project }),
  /** Die Kopien der Einträge, vom Server und von diesem Rechner. */
  copies: (project: string) => invoke<CopyList>("server_copies", { project }),
  restoreCopy: (project: string, id: string, there: boolean) => invoke<PublishState>("server_copy_restore", { project, id, there }),
  /** Ob Kopien auch auf diesem Rechner liegen. */
  copiesHere: (project: string, on: boolean) => invoke<PublishState>("server_copies_here", { project, on }),
  clearCopies: (project: string) => invoke<void>("server_copies_clear", { project }),
  /** Mit `folder` sollen die Dateien nur in einen Ordner. */
  prepare: (project: string, commit: string | null = null, folder = false) => invoke<Prepared>("publish_prepare", { project, commit, folder }),
  cancel: (project: string) => invoke<void>("publish_cancel", { project }),
  discard: (project: string) => invoke<void>("publish_discard", { project }),
  look: (project: string, id: number) => invoke<Review>("publish_look", { project, id }),
  go: (project: string, id: number, replace: boolean, acceptOpen: boolean, stay: boolean, hidden: boolean, begin: Begin | null = null) =>
    invoke<Outcome>("publish_go", { project, id, replace, acceptOpen, stay, hidden, begin }),
  /** Zeigt den bestätigten Stand unter einer eigenen Adresse. */
  show: (project: string, id: number, acceptOpen: boolean) => invoke<PublishState>("publish_show", { project, id, acceptOpen }),
  /** Legt genau die gezeigten Dateien zum Veröffentlichen bereit. */
  adopt: (project: string) => invoke<Review>("publish_adopt", { project }),
  /** Das Bild zum Teilen, falls DEVwerft es ergänzt. */
  picture: (project: string, id: number) => invoke<string | null>("publish_picture", { project, id }),
  withdraw: (project: string) => invoke<PublishState>("publish_withdraw", { project }),
  export: (project: string, id: number, folder: string, acceptOpen: boolean, hidden: boolean) =>
    invoke<string>("publish_export", { project, id, folder, acceptOpen, hidden }),
  offline: (project: string) => invoke<PublishState>("publish_offline", { project }),
  forget: (project: string) => invoke<PublishState>("publish_forget", { project }),
  open: (project: string, draft = false) => invoke<void>("publish_open", { project, draft }),
  /** Die Adresse als QR-Code (SVG). */
  qr: (project: string, draft = false) => invoke<string>("publish_qr", { project, draft }),
};

/** Die Adresse, unter der das Produkt erscheint oder erscheinen soll. */
export function address(state: PublishState): string {
  if (state.url) return state.url.replace(/^https?:\/\//, "");
  return state.target?.kind === "netlify" ? `${state.target.name}.netlify.app` : "";
}

/** Geht dieser Stand erst als Entwurf? `rooted`: erst nach einer kleinen Änderung am Produkt. */
export function draftable(state: PublishState, review: Review): "yes" | "rooted" | "no" {
  if (review.server || review.draft || !state.can_draft) return "no";
  return review.rooted && state.target?.kind === "webspace" ? "rooted" : "yes";
}

/** Was vor dem Weitergeben zu wissen ist, wenn der Entwurf dieselben Einträge benutzt. */
export function draftEntries(state: PublishState, draft: Draft): string | null {
  if (draft.entries === "everyone") return t("publish.draft.everyone");
  return draft.entries === "browser" && state.online ? t("publish.draft.browser") : null;
}

/** Passt das gewählte Ziel zum Produkt? Mit eigener Datenbank geht es nur auf den eigenen Server. */
export function targetFits(state: Pick<PublishState, "target" | "server">): boolean {
  return !!state.target && state.server === (state.target.kind === "server");
}

/** Wo das Produkt steht, in Kurzform. */
export function targetName(target: Target): string {
  if (target.kind === "netlify") return "Netlify";
  return target.kind === "webspace" ? `${target.host}, ${target.folder}` : target.host;
}

/** Was der Blick auf den Server ergab, Zeile für Zeile. */
export function checkupLines(found: Checkup, target: Pick<ServerTarget, "host" | "url">): { ok: boolean; text: string }[] {
  const name = target.url.replace(/^https?:\/\//, "");
  const docker = found.docker === "missing" && !found.can_install ? "byHand" : found.docker;
  return [
    { ok: true, text: t("publish.server.reached", { system: found.system || target.host }) },
    { ok: found.docker === "ready", text: t(`publish.server.docker.${docker}`) },
    ...found.busy.map(({ port, by }) => ({
      ok: false,
      text: by ? t("publish.server.port", { port, by }) : t("publish.server.portUnknown", { port }),
    })),
    ...(found.busy.length ? [] : [{ ok: true, text: t("publish.server.ports") }]),
    { ok: found.enough_space, text: t(found.enough_space ? "publish.server.space" : "publish.server.noSpace") },
    { ok: found.naming === "here", text: t(`publish.server.naming.${found.naming}`, { name, host: target.host }) },
  ];
}

type SmallGap = "description" | "language" | "notFound";

/** Was dem vorbereiteten Stand am gewählten Ort zum Rundsein fehlt. */
export function openGaps(review: Pick<Review, "gaps" | "preview">, netlify: boolean): { links: DeadLink[]; small: SmallGap[] } {
  const { gaps, preview } = review;
  const small: SmallGap[] = [];
  if (!preview.description) small.push("description");
  if (gaps.no_language) small.push("language");
  // Auf dem Webspace bestimmt der Anbieter, welche Seite dann erscheint.
  if (gaps.no_not_found && netlify) small.push("notFound");
  return { links: gaps.links.filter((link) => !(netlify && link.netlify_finds)), small };
}

export function smallGap(gap: SmallGap): string {
  return t(`publish.gaps.${gap}`);
}

/** Der Wunsch, aus dem der Agent die Lücken schließt. */
export function gapsWish(gaps: ReturnType<typeof openGaps>): string {
  const links = gaps.links.map((link) => `- ${t("publish.gaps.link", { target: link.target, page: link.page })}`);
  return [...(links.length ? [t("publish.wish.links"), ...links] : []), ...gaps.small.map((gap) => t(`publish.wish.${gap}`))].join("\n");
}

/** Ist die Adresse nur ein Wunsch? Der Name kann bei Netlify vergeben sein. */
export function addressOpen(state: PublishState): boolean {
  return state.target?.kind === "netlify" && !state.url;
}

/** Ohne `https://` erlauben Browser den Vorrat für unterwegs nicht. */
export function offlineHere(state: PublishState, offline: Offline): Offline {
  return state.url?.startsWith("http://") ? null : offline;
}

export function sizeText(bytes: number, locale: string): string {
  const [value, unit] = bytes < 1024 * 1024 ? [Math.max(bytes / 1024, 0.1), "KB"] : [bytes / 1024 / 1024, "MB"];
  return `${value.toLocaleString(locale, { maximumFractionDigits: value < 10 ? 1 : 0 })} ${unit}`;
}

export function progressText(progress: Progress): string {
  if (progress.step === "server") return t(`publish.now.server.${progress.stage}`);
  if (progress.step !== "uploading") return t(`publish.now.${progress.step}`);
  if (!progress.total) return t("publish.now.connecting");
  if (progress.done === progress.total) return t("publish.now.finishing");
  return t("publish.now.uploading", { done: progress.done, total: progress.total });
}

/** Was nach dem Veröffentlichen gilt. Zu `setback` gehört `setbackText`. */
export function outcomeText(outcome: Exclude<Outcome, { result: "setback" }>): string {
  if (outcome.result === "unclear") return t(`publish.done.${outcome.doubt}`);
  if (outcome.result === "incomplete") return t("publish.done.incomplete");
  const tried = outcome.feature ? ` ${t("publish.done.tried", { feature: outcome.feature })}` : "";
  return t("publish.done.fine") + tried;
}

/** Woran es online lag, in einem Satz. */
export function flawText(flaw: Flaw): string {
  if (flaw.flaw === "route") {
    return t("publish.flaw.route", { feature: flaw.feature, failure: failureText({ ...flaw, detail: "" }) });
  }
  return t(`publish.flaw.${flaw.flaw}`, flaw);
}

/** Welche Fassung jetzt online ist und warum. */
export function setbackText(setback: Setback): string {
  const why = flawText(setback);
  if (!setback.kept) return t("publish.setback.back", { why });
  const message = setback.kept.why === "failed" ? said(setback.kept.message) : "";
  return `${t("publish.setback.stays", { why })} ${t(`publish.kept.${setback.kept.why}`, { message })}`;
}

/** Der Wunsch, aus dem der Agent die Reparatur baut. */
export function setbackWish(setback: Flaw): string {
  return t("publish.wish.setback", { why: flawText(setback) });
}

/** Nach so langer Zeit ohne Kopie stimmt etwas nicht. */
const COPY_LATE = 3 * 86_400;

/** Steht es um die Kopien gut? Der Satz für die Karte, ohne den Server zu fragen. */
export function copiesText(copies: CopyNews, online: boolean, now = Date.now() / 1000): { ok: boolean; text: string } {
  if (copies.trouble) return { ok: false, text: t("publish.copies.trouble", { why: said(copies.trouble) }) };
  if (!copies.checked_at) return { ok: true, text: t("publish.copies.soon") };
  if (!copies.newest) return { ok: !online || now - copies.checked_at < COPY_LATE, text: t("publish.copies.none") };
  // Entscheidend ist, wie alt die Kopie beim letzten Blick war. Seitdem kann es nur neuere geben.
  const late = online && copies.checked_at - copies.newest > COPY_LATE;
  return { ok: !late, text: t(late ? "publish.copies.late" : "publish.copies.fine", { time: ago(copies.newest, now) }) };
}

/** Was eine Kopie ist und wo sie liegt, in einer Zeile. */
export function copyLine(row: CopyRow): string {
  const where = row.there && row.here ? "both" : row.there ? "there" : "here";
  return [
    ...(row.kind === "daily" ? [] : [t(`publish.copies.${row.kind}`)]),
    ...(row.entries === null ? [] : [t("publish.copies.entries", { count: row.entries })]),
    t(`publish.copies.${where}`),
  ].join(" · ");
}

/** Name einer früheren Fassung: der gesicherte Schritt dahinter, falls bekannt. */
export function releaseLabel(commit: string, savepoints: Pick<Savepoint, "commit" | "label" | "name">[]): string {
  const state = savepoints.find((s) => s.commit === commit);
  return state ? stateName(state) : t("publish.version", { id: commit.slice(0, 7) });
}

export function emptyWebspace(): WebspaceTarget {
  return { host: "", port: 22, user: "", folder: "", url: "https://", fingerprint: null };
}

export function emptyServer(): ServerTarget {
  return { host: "", port: 22, user: "root", url: "", fingerprint: "" };
}

/** Startet das Paket auf dem eigenen Server. Die Adresse setzt der Mensch ein. */
export const SERVER_COMMAND = "DOMAIN=notizen.example.de docker compose up -d --build";
/** Holt auf dem Server den Link für das erste Konto, wenn neue Konten eine Einladung brauchen. */
export const INVITE_COMMAND = "DOMAIN=notizen.example.de docker compose exec app node server/invite.js";

/** Wer sich auf dem eigenen Server ein Konto anlegen kann. Ohne Prüfung gilt das Offene. */
export function signUpText(report: StrangerReport): string {
  return t(report.open_sign_up === false ? "publish.review.signUp.invited" : "publish.review.signUp.open");
}

/** Darf es ohne eigene Bestätigung online gehen? Spiegel von `Report::clear`. */
export function strangerClear(report: StrangerReport): boolean {
  return !report.exposures.length && !report.doubts.length;
}

/** Ein Fund in einem Satz: was, für wen, und ob es wirklich zu sehen war. */
export function exposureText(e: Exposure): string {
  const parts = [t(`publish.stranger.${e.place}`, { name: e.name })];
  if (e.place !== "file") {
    // Bei Rollen in Gruppen geht es immer darum, dass jemand mehr ändern kann, als er darf.
    const { audience } = e;
    if (audience === "writers" || audience === "readers") parts.push(t(`publish.stranger.${audience}.change`));
    else parts.push(t(`publish.stranger.${audience}${e.change ? ".change" : ""}`));
    if (e.seen) parts.push(t("publish.stranger.seen", { fields: e.fields.join(", ") || "–" }));
  }
  return parts.join(" ");
}

export function doubtText(d: Doubt): string {
  return t(`publish.stranger.doubt.${d.doubt}`, "name" in d ? { name: d.name } : {});
}

/** Der Wunsch, aus dem der Agent die Reparatur baut. */
export function repairWish(report: StrangerReport): string {
  const list = [...report.exposures.map(exposureText), ...report.doubts.filter((d) => d.doubt !== "server").map(doubtText)];
  return `${t("publish.wish.stranger")}\n${list.map((line) => `- ${line}`).join("\n")}`;
}
