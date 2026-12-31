// Übersetzung der Oberfläche. Texte liegen je Bereich in `messages/`, jede
// Datei enthält Deutsch und Englisch. Neue Bereiche hier eintragen.
//
//   import { t } from "#lib/i18n/index.svelte";
//   {t("nav.overview")}            → „Übersicht“ / „Overview“
//   {t("x.count", { count: 3 })}   → Pluralform nach Sprache

import { DEFAULT_LOCALE, LOCALE_KEY, detectLocale, render, type Locale, type Message, type Params } from "./core";
import activity from "./messages/activity";
import archive from "./messages/archive";
import attachments from "./messages/attachments";
import automations from "./messages/automations";
import speech from "./messages/speech";
import autopilot from "./messages/autopilot";
import backup from "./messages/backup";
import ciwatch from "./messages/ciwatch";
import care from "./messages/care";
import common from "./messages/common";
import companion from "./messages/companion";
import demo from "./messages/demo";
import design from "./messages/design";
import damaged from "./messages/damaged";
import diagnostics from "./messages/diagnostics";
import effort from "./messages/effort";
import overhaul from "./messages/overhaul";
import evals from "./messages/evals";
import examples from "./messages/examples";
import explain from "./messages/explain";
import files from "./messages/files";
import gitsync from "./messages/gitsync";
import hunks from "./messages/hunks";
import handbook from "./messages/handbook";
import hunt from "./messages/hunt";
import proof from "./messages/proof";
import insight from "./messages/insight";
import ideas from "./messages/ideas";
import inbox from "./messages/inbox";
import journey from "./messages/journey";
import takeover from "./messages/takeover";
import publish from "./messages/publish";
import records from "./messages/records";
import share from "./messages/share";
import space from "./messages/space";
import leaks from "./messages/leaks";
import licenses from "./messages/licenses";
import learnmcp from "./messages/learnmcp";
import foreign from "./messages/foreign";
import forges from "./messages/forges";
import git from "./messages/git";
import localModel from "./messages/localModel";
import logins from "./messages/logins";
import modelCheck from "./messages/modelCheck";
import models from "./messages/models";
import newProject from "./messages/newProject";
import onboarding from "./messages/onboarding";
import projects from "./messages/projects";
import roadmap from "./messages/roadmap";
import sessions from "./messages/sessions";
import awake from "./messages/awake";
import checkLimit from "./messages/checkLimit";
import sandbox from "./messages/sandbox";
import setup from "./messages/setup";
import skills from "./messages/skills";
import taste from "./messages/taste";
import palette from "./messages/palette";
import queue from "./messages/queue";
import resume from "./messages/resume";
import rewind from "./messages/rewind";
import requests from "./messages/requests";
import research from "./messages/research";
import prTalks from "./messages/prTalks";
import review from "./messages/review";
import securityWatch from "./messages/securityWatch";
import shell from "./messages/shell";
import terminal from "./messages/terminal";
import trial from "./messages/trial";
import preview from "./messages/preview";
import usable from "./messages/usable";
import week from "./messages/week";
import careReport from "./messages/careReport";
import toolbox from "./messages/toolbox";
import trust from "./messages/trust";
import updates from "./messages/updates";
import lead from "./messages/lead";
import health from "./messages/health";
import upgrade from "./messages/upgrade";
import shield from "./messages/shield";
import uptime from "./messages/uptime";
import { plain, translator } from "./said";

export { LOCALES, type Locale } from "./core";

/** Alle Bereiche. Neue Dateien aus `messages/` hier anhängen. */
export const modules = [shell, files, palette, onboarding, common, projects, sandbox, checkLimit, awake, setup, sessions, attachments, speech, skills, newProject, git, forges, models, modelCheck, localModel, logins, companion, demo, care, leaks, licenses, roadmap, activity, archive, prTalks, review, hunks, insight, hunt, proof, gitsync, queue, resume, rewind, requests, research, ideas, inbox, design, journey, takeover, taste, publish, records, share, space, learnmcp, effort, evals, examples, explain, automations, autopilot, backup, ciwatch, securityWatch, terminal, updates, handbook, foreign, toolbox, trust, damaged, diagnostics, trial, usable, week, careReport, overhaul, preview, upgrade, health, uptime, shield, lead] as const;

const catalogs = {
  de: Object.assign({}, ...modules.map((m) => m.de)) as Record<string, Message>,
  en: Object.assign({}, ...modules.map((m) => m.en)) as Record<string, Message>,
};

type Module = (typeof modules)[number];
type KeysOf<M> = M extends { de: infer D } ? keyof D & string : never;
export type MessageKey = KeysOf<Module>;

class I18n {
  locale = $state<Locale>(DEFAULT_LOCALE);

  constructor() {
    const storage = globalThis.localStorage;
    this.locale = detectLocale(storage?.getItem(LOCALE_KEY), globalThis.navigator?.languages ?? []);
    this.apply();
  }

  set(locale: Locale) {
    this.locale = locale;
    globalThis.localStorage?.setItem(LOCALE_KEY, locale);
    this.apply();
  }

  private apply() {
    if (globalThis.document) globalThis.document.documentElement.lang = this.locale;
  }
}

export const i18n = new I18n();

/** Text in der aktuellen Sprache. Fehlt er, gilt Deutsch, dann der Schlüssel. */
export function t(key: MessageKey, params?: Params): string {
  const message = catalogs[i18n.locale][key] ?? catalogs.de[key];
  return message === undefined ? key : render(message, params, i18n.locale);
}

/** Meldungen aus dem Rust-Kern: deutscher Satz → englischer Satz. Neue Dateien in `core/` zählen von selbst. */
export const coreMessages = Object.values(
  import.meta.glob<Record<string, string>>("./core/*.ts", { eager: true, import: "default" }),
);
const english = translator(Object.assign({}, ...coreMessages));

/**
 * Eine Meldung aus dem Kern in der aktuellen Sprache (ADR-0089). Fehler von Befehlen
 * übersetzt schon `#lib/tauri`, das hier ist für Ereignisse und gespeicherte Daten.
 */
export function said(text: string): string {
  return plain(i18n.locale === "en" ? english(text) : text, t);
}

/** Zahl nach Sprache formatiert. */
export function formatNumber(n: number, options?: Intl.NumberFormatOptions): string {
  return n.toLocaleString(i18n.locale, options);
}

/** Datum nach Sprache formatiert. */
export function formatDate(d: Date | number, options?: Intl.DateTimeFormatOptions): string {
  return new Date(d).toLocaleDateString(i18n.locale, options);
}

/** Text in einer bestimmten Sprache, z. B. als Suchbegriff in der Befehlspalette. */
export function tIn(locale: Locale, key: MessageKey, params?: Params): string {
  const message = catalogs[locale][key] ?? catalogs.de[key];
  return message === undefined ? key : render(message, params, locale);
}

/**
 * Bezeichnungen je Wert als Objekt, z. B. `labels("care.reason")["merged"]`
 * liest `care.reason.merged` in der aktuellen Sprache.
 */
export function labels<K extends string>(prefix: string): Record<K, string> {
  return new Proxy({} as Record<K, string>, {
    get: (_, key) => (typeof key === "string" ? t(`${prefix}.${key}` as MessageKey) : undefined),
  });
}
