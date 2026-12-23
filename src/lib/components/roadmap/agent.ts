import { t } from "#lib/i18n/index.svelte";
import { Channel, invoke } from "@tauri-apps/api/core";
import { withBudget } from "#lib/budget.svelte";
import { hooksConsent, toolLabel, type HarnessInfo, type SessionEvent, type SessionRequest } from "#lib/harness";
import { agentLine } from "#lib/roadmap";

const HARNESS_KEY = "devwerft.harness";

export interface AgentResult {
  success: boolean;
  summary: string;
}

/**
 * Lässt den Agenten im Hintergrund einen Auftrag im Repository erledigen
 * (Planen oder Einplanen). Die Arbeitsweise steuert die Sitzung selbst; hier
 * kommen nur kurze Statuszeilen an.
 */
export async function runAgent(
  repo: string,
  task: string,
  onLine: (line: string) => void,
): Promise<AgentResult> {
  const harnesses = await invoke<HarnessInfo[]>("harnesses");
  const preferred = globalThis.localStorage?.getItem(HARNESS_KEY);
  const harness =
    harnesses.find((h) => h.installed && h.kind === preferred) ?? harnesses.find((h) => h.installed);
  if (!harness) throw new Error(t("roadmap.noAgent"));

  return new Promise<AgentResult>((resolve, reject) => {
    const channel = new Channel<SessionEvent>();
    channel.onmessage = (event) => {
      if (event.kind === "finished") {
        resolve({ success: event.success, summary: event.summary });
        return;
      }
      const line = event.kind === "tool" ? `${toolLabel(event.name)} ${event.detail}`.trim() : agentLine(event);
      if (line) onLine(line);
    };
    const request: SessionRequest = { harness: harness.kind, workdir: repo, task, autonomy: "careful", resume: null, ask: false };
    withBudget(repo, (overBudget) =>
      invoke<number>("session_start", { request, hooks: hooksConsent(), onEvent: channel, overBudget }),
    ).catch(reject);
  });
}
