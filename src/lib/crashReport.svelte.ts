// Welcher Fehlerbericht gerade offen ist: nach einem Absturz von selbst,
// sonst über „Einrichtung“ (ADR-0055).
import { diagnosticsApi, type Report } from "#lib/diagnostics";

class CrashReport {
  report = $state<Report | null>(null);

  /** Beim Start: zeigt nur einen neuen Absturz. */
  async check() {
    const report = await diagnosticsApi.report().catch(() => null);
    if (report?.pending) this.report = report;
  }

  async show() {
    this.report = await diagnosticsApi.report();
  }

  async close() {
    const pending = this.report?.pending;
    this.report = null;
    if (pending) await diagnosticsApi.seen().catch(() => {});
  }
}

export const crashReport = new CrashReport();
