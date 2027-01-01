<script lang="ts" module>
  export type SessionMode = "flow" | "free" | "parallel";
</script>

<script lang="ts">
  import ProtectionBadge from "#lib/components/ProtectionBadge.svelte";
  import { t } from "#lib/i18n/index.svelte";

  // Kopfbereich der Sitzungsansicht mit Modus-Umschalter und Schutz-Anzeige.
  let {
    mode,
    workdir,
    hasEntries,
    running,
    onModeChange,
    onNewSession,
  }: {
    mode: SessionMode;
    workdir: string;
    hasEntries: boolean;
    running: boolean;
    onModeChange: (next: SessionMode) => void;
    onNewSession: () => void;
  } = $props();
</script>

<header>
  <div>
    <h1>{t("sessions.title")}</h1>
    <p class="ui-muted">
      {mode === "flow" ? t("sessions.flowIntro") : mode === "parallel" ? t("sessions.parallelIntro") : t("sessions.freeIntro")}
    </p>
  </div>
  <div class="head-actions">
    <ProtectionBadge project={workdir} />
    {#if mode === "free" && hasEntries}
      <button class="ui-btn" onclick={onNewSession} title={running ? t("sessions.keepsRunning") : undefined}>
        {running ? t("sessions.all") : t("sessions.new")}
      </button>
    {/if}
    <div class="segments" role="tablist" aria-label={t("sessions.mode")}>
      <button
        role="tab"
        aria-selected={mode === "flow"}
        class={{ active: mode === "flow" }}
        onclick={() => onModeChange("flow")}
        disabled={running}
      >
        {t("sessions.modeFlow")}
      </button>
      <button
        role="tab"
        aria-selected={mode === "free"}
        class={{ active: mode === "free" }}
        onclick={() => onModeChange("free")}
      >
        {t("sessions.modeFree")}
      </button>
      <button
        role="tab"
        aria-selected={mode === "parallel"}
        class={{ active: mode === "parallel" }}
        onclick={() => onModeChange("parallel")}
        disabled={running}
      >
        {t("sessions.modeParallel")}
      </button>
    </div>
  </div>
</header>

<style>
  header { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; margin-bottom: 16px; }
  h1 { font-size: 22px; margin: 0 0 4px; }
  p { margin: 0; }
  .head-actions { display: flex; align-items: center; gap: 10px; }
  .segments { display: flex; background: var(--neutral-bg); border-radius: 8px; padding: 3px; gap: 2px; font-size: 13px; }
  .segments button { all: unset; padding: 4px 10px; border-radius: 6px; cursor: pointer; white-space: nowrap; }
  .segments button.active { background: var(--surface); box-shadow: 0 1px 2px rgb(0 0 0 / 0.08); font-weight: 500; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .segments button.active { background: var(--bg); }
  }
  :global(:root[data-theme="dark"]) .segments button.active { background: var(--bg); }
</style>
