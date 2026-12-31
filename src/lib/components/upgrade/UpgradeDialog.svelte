<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Fragt vor einer Umstellung, welcher Agent sie macht (ADR-0091).
  import CommandNote from "#lib/components/CommandNote.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import type { Autonomy, HarnessInfo, HarnessKind } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { invoke } from "#lib/tauri";
  import { jumpText, levels, upgradeApi, usable, type Jump } from "#lib/upgrade.svelte";

  let { project, jump, onClose, onStarted }: { project: string; jump: Jump; onClose: () => void; onStarted: () => void } = $props();

  let agents = $state<HarnessInfo[] | null>(null);
  let harness = $state<HarnessKind | null>(null);
  let autonomy = $state<Autonomy>("careful");
  let busy = $state(false);
  let error = $state<string | null>(null);

  const allowed = $derived(levels(agents?.find((h) => h.kind === harness)));

  $effect(() => {
    if (allowed.length && !allowed.some((level) => level === autonomy)) autonomy = allowed[0];
  });

  invoke<HarnessInfo[]>("harnesses")
    .then((all) => {
      agents = usable(all);
      harness = agents[0]?.kind ?? null;
    })
    .catch((err) => (error = String(err)));

  async function start() {
    if (!harness) return;
    busy = true;
    error = null;
    try {
      await upgradeApi.start({ project, jump, harness, autonomy });
      onStarted();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog open label={t("upgrade.title")} {onClose}>
  <div class="body">
    <h2>{t("upgrade.title")}</h2>
    <p class="mono">{jumpText(jump)}</p>
    <p>{t("upgrade.intro")}</p>
    <p class="muted">{t("upgrade.safe")}</p>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    {#if agents && !agents.length}
      <div class="notice warn">{t("upgrade.noAgent")}</div>
    {:else if agents}
      <div class="choices">
        <label>
          {t("upgrade.agent")}
          <select class="ui-input" bind:value={harness} disabled={busy}>
            {#each agents as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
          </select>
        </label>
        <label>
          {t("upgrade.autonomy")}
          <select class="ui-input" bind:value={autonomy} disabled={busy}>
            {#each allowed as level (level)}<option value={level}>{t(`autonomy.${level}`)}</option>{/each}
          </select>
        </label>
        <CommandNote {harness} {project} {autonomy} />
      </div>
    {/if}
    <div class="buttons">
      <button class="secondary" onclick={onClose}>{t("upgrade.cancel")}</button>
      <button class="primary" onclick={start} disabled={busy || !harness}>{t("upgrade.start")}</button>
    </div>
  </div>
</Dialog>

<style>
  .body { display: flex; flex-direction: column; gap: 12px; }
  .body p, .body h2, .notice { margin: 0; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 13px; overflow-wrap: anywhere; }
  .choices { display: grid; gap: 10px; }
  .choices label { display: grid; gap: 4px; font-size: 13px; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; }
</style>
