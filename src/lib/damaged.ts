// Beschädigte Dateien, die beiseiteliegen (ADR-0105).
// Spiegel von crates/devwerft-core/src/damaged.rs.
import { invoke } from "#lib/tauri";
import { t, type MessageKey } from "#lib/i18n/index.svelte";

export interface Damaged {
  name: string;
  copy: string;
  at: number;
  /** Bis zur Bestätigung startet kein Agent. */
  halts: boolean;
}

export const damagedApi = {
  list: () => invoke<Damaged[]>("damaged_list"),
  confirm: (copies: string[]) => invoke<void>("damaged_confirm", { copies }),
};

/** Mit diesem Satz hält der Kern Agenten an. Das Budget selbst ist dann nicht aufgebraucht. */
export const HALTED =
  "Eine Datei mit Einstellungen war beschädigt. Kein Agent startet, bis du den Hinweis oben in DEVwerft am Rechner bestätigt hast.";

/** Was in der Datei stand, in den Worten der Oberfläche. */
export const AREAS: Record<string, MessageKey> = {
  "accounts.json": "damaged.area.accounts",
  "arbeitskopien.json": "damaged.area.copies",
  "automation-vorschlaege.json": "damaged.area.automations",
  "automationen.json": "damaged.area.automations",
  "autopilot.json": "damaged.area.autopilot",
  "backup.json": "damaged.area.backup",
  "budget.json": "damaged.area.budget",
  "ci-reparaturen.json": "damaged.area.repairs",
  "ci-waechter.json": "damaged.area.ciWatch",
  "ci-wackelig.json": "damaged.area.flaky",
  "codegesundheit.json": "damaged.area.health",
  "devices.json": "damaged.area.devices",
  "geplant.json": "damaged.area.planned",
  "ideen.json": "damaged.area.ideaSettings",
  "inbox.json": "damaged.area.inbox",
  "journeys.json": "damaged.area.products",
  "learning.json": "damaged.area.learning",
  "vom-handy.json": "damaged.area.fromPhone",
  "link-settings.json": "damaged.area.link",
  "luecken.json": "damaged.area.shield",
  "mcp-secrets.json": "damaged.area.mcp",
  "models.json": "damaged.area.models",
  "verratene-schluessel.json": "damaged.area.leaks",
  "produktschluessel.json": "damaged.area.keys",
  "projects.json": "damaged.area.projects",
  "pruefungen.json": "damaged.area.checks",
  "publications.json": "damaged.area.publications",
  "review-notes.json": "damaged.area.notes",
  "reviews.json": "damaged.area.reviews",
  "sandbox.json": "damaged.area.sandbox",
  "security-watch.json": "damaged.area.security",
  "speicherplatz.json": "damaged.area.space",
  "talks.json": "damaged.area.talks",
  "terminals.json": "damaged.area.terminals",
  "trust.json": "damaged.area.trust",
  "umstellungen.json": "damaged.area.upgrades",
  "projektleitung.json": "damaged.area.lead",
  "uptime.json": "damaged.area.uptime",
  "verlauf.json": "damaged.area.tidy",
  "vorlieben.json": "damaged.area.taste",
  "wachhalten.json": "damaged.area.awake",
  "wartefrist.json": "damaged.area.cooldown",
};

/** Ideenlisten heißen nach ihrem Projekt, deshalb ohne eigenen Eintrag. */
export const areaOf = (name: string) =>
  Object.hasOwn(AREAS, name) ? t(AREAS[name]) : /^[0-9a-f]{16}\.json$/.test(name) ? t("damaged.area.ideas") : name;
