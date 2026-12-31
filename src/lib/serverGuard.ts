// Der kleine Wächter auf dem eigenen Server (ADR-0164). Spiegel der Rust-Typen aus
// crates/devwerft-core/src/uptime/guard.rs und src-tauri/src/commands/server_guard.rs.
import { invoke } from "#lib/tauri";
import { when } from "#lib/history";
import { i18n, t } from "#lib/i18n/index.svelte";
import type { UptimeState } from "#lib/uptime";

export interface GuardEvent {
  kind: "crash" | "silent" | "gap";
  at: number;
  until: number | null;
  restarted: number | null;
  mail: "sent" | "unclear" | "failed" | "muted" | "off" | null;
}

export interface Guarding {
  guard: {
    order: { title: string; url: string; to: string | null; language: string; zone: string };
    awake: boolean;
    mailbox: boolean;
    /** Das Neueste zuletzt. */
    events: GuardEvent[];
  };
  read_at: number;
  /** Der Server lehnt den Zugang ab. */
  refused: boolean;
}

export interface MailTest {
  result: "sent" | "no-mailbox" | "no-product" | "access" | "later" | "never" | "unclear";
  code?: number | null;
}

export const guardApi = {
  /** Uhrzeiten in der E-Mail folgen diesem Rechner, der Server hat oft eine andere Zeitzone. */
  set: (project: string, to: string) =>
    invoke<UptimeState>("guard_set", {
      project,
      to: to.trim() || null,
      language: i18n.locale,
      zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    }),
  off: (project: string) => invoke<UptimeState>("guard_off", { project }),
  read: (project: string) => invoke<UptimeState>("guard_read", { project }),
  test: (project: string) => invoke<MailTest>("guard_test", { project }),
};

/** Was geschah, wie lange und was daraufhin passierte. */
export function eventText(event: GuardEvent): string {
  const time = when(event.at);
  const lasted =
    event.until === null ? t("uptime.guard.ongoing", { time }) : t("uptime.guard.lasted", { time, count: Math.max(1, Math.round((event.until - event.at) / 60)) });
  const after = [
    event.restarted && t("uptime.guard.restarted"),
    event.mail && event.mail !== "off" && t(`uptime.guard.mail.${event.mail}`),
  ].filter(Boolean);
  return `${t(`uptime.guard.${event.kind}`)}: ${[lasted, ...after].join(", ")}`;
}

export function testText({ result, code }: MailTest): string {
  return [t(`uptime.guard.test.${result}`), code && t("uptime.guard.code", { code })].filter(Boolean).join(" ");
}
