<script lang="ts">
  // Wer arbeitet und was er darf (ADR-0110).
  import AccountNote from "#lib/components/AccountNote.svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import { AUTONOMY_LEVELS, type HarnessInfo } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { AT_ONCE, allowAll, fitted, summary, type Settings } from "#lib/lead";
  import { levels } from "#lib/upgrade.svelte";

  let { project, settings, agents, onChange }: { project: string; settings: Settings; agents: HarnessInfo[]; onChange: (settings: Settings) => void } = $props();

  const info = $derived(agents.find((h) => h.kind === settings.harness));
  const allowed = $derived(levels(info));
  const all = $derived(allowAll(settings, info));
  const everything = $derived(settings.autonomy === all.autonomy && settings.merge && settings.push);
  const change = (part: Partial<Settings>) => onChange(fitted({ ...settings, ...part }, agents));
</script>

<details class="card settings">
  <summary><strong>{t("lead.settings")}</strong><span class="muted">{summary(settings, info)}</span></summary>
  <div class="grid">
    <label>{t("lead.agent")}
      <select class="ui-input" value={settings.harness} onchange={(e) => change({ harness: e.currentTarget.value as Settings["harness"] })}>
        {#each agents as agent (agent.kind)}<option value={agent.kind}>{agent.label}</option>{/each}
      </select>
    </label>
    <label>{t("lead.autonomy")}
      <select class="ui-input" value={settings.autonomy} onchange={(e) => change({ autonomy: e.currentTarget.value as Settings["autonomy"] })}>
        {#each AUTONOMY_LEVELS.filter((l) => allowed.some((a) => a === l.value)) as level (level.value)}<option value={level.value}>{level.label}</option>{/each}
      </select>
    </label>
    <label>{t("lead.atOnce")}
      <select class="ui-input" value={settings.at_once} onchange={(e) => change({ at_once: Number(e.currentTarget.value) })}>
        {#each Array.from({ length: AT_ONCE }, (_, i) => i + 1) as n (n)}<option value={n}>{n}</option>{/each}
      </select>
    </label>
    <CommandNote harness={settings.harness} {project} autonomy={settings.autonomy} />
    <label class="check"><input type="checkbox" checked={settings.merge} onchange={(e) => change({ merge: e.currentTarget.checked, push: settings.push && e.currentTarget.checked })} />{t("lead.merge")}</label>
    <label class="check"><input type="checkbox" checked={settings.push} disabled={!settings.merge} onchange={(e) => change({ push: e.currentTarget.checked })} />{t("lead.push")}</label>
    <div class="all">
      <label class="check"><input type="checkbox" checked={settings.resume} onchange={(e) => change({ resume: e.currentTarget.checked })} />{t("lead.resume")}</label>
      <p class="muted">{t("lead.resumeText")}</p>
    </div>
    <div class="all">
      <button class="secondary" disabled={everything} onclick={() => onChange(all)}>{t("lead.allowAll")}</button>
      <p class="muted">{t("lead.allowAllText")}</p>
    </div>
    <div class="all"><AccountNote harness={settings.harness} {project} /></div>
  </div>
</details>

<style>
  .settings { padding: 12px 16px; margin-bottom: 16px; }
  summary { cursor: pointer; display: flex; flex-wrap: wrap; gap: 2px 12px; align-items: baseline; }
  summary::before { content: "▸"; color: var(--text-subtle); }
  .settings[open] > summary::before { content: "▾"; }
  summary .muted { font-size: 13px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 12px; margin-top: 14px; }
  label { display: grid; gap: 4px; font-weight: 500; font-size: 13px; }
  label select { width: 100%; min-width: 0; }
  .check { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; font-weight: 400; }
  .all { grid-column: 1 / -1; }
  .all p { margin: 6px 0 0; font-size: 13px; line-height: 1.5; }
  .all:empty { display: none; }
</style>
