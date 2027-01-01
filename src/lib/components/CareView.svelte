<script lang="ts">
  import { untrack } from "svelte";
  import { t } from "#lib/i18n/index.svelte";
  import AutopilotCare from "./care/AutopilotCare.svelte";
  import BranchCare from "./care/BranchCare.svelte";
  import DepsCare from "./care/DepsCare.svelte";
  import HealthCare from "./care/HealthCare.svelte";
  import ReleaseCare from "./care/ReleaseCare.svelte";
  import ReviewCare from "./care/ReviewCare.svelte";
  import SecurityCare from "./care/SecurityCare.svelte";
  import TriageCare from "./care/TriageCare.svelte";

  import { inbox } from "#lib/inbox.svelte";
  import type { TriageItem } from "#lib/care";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016).
  let { repo, onBuildIssue }: { repo: string; onBuildIssue?: (item: TriageItem) => void } = $props();

  const tabs = ["autopilot", "branches", "deps", "security", "releases", "triage", "reviews", "health"] as const;
  let tab = $state<(typeof tabs)[number]>(
    untrack(() => {
      const place = inbox.take(repo, ["reviews", "upgrade", "health"])?.place;
      return place === "upgrade" ? "deps" : place === "reviews" || place === "health" ? place : "autopilot";
    }),
  );
</script>

<header>
  <h1>{t("care.title")}</h1>
</header>

{#if repo}
  <p class="muted care-path">{t("care.intro")}</p>
  <div class="tabs" role="tablist">
    {#each tabs as name}
      <button role="tab" aria-selected={tab === name} class:active={tab === name} onclick={() => (tab = name)}>{t(`care.tab.${name}`)}</button>
    {/each}
  </div>
  {#key repo}
    {#if tab === "autopilot"}
      <AutopilotCare {repo} />
    {:else if tab === "branches"}
      <BranchCare {repo} />
    {:else if tab === "deps"}
      <DepsCare {repo} />
    {:else if tab === "security"}
      <SecurityCare {repo} />
    {:else if tab === "releases"}
      <ReleaseCare {repo} />
    {:else if tab === "triage"}
      <TriageCare {repo} {onBuildIssue} />
    {:else if tab === "reviews"}
      <ReviewCare {repo} />
    {:else if tab === "health"}
      <HealthCare {repo} />
    {/if}
  {/key}
{/if}

<style>
  .care-path { margin: -8px 0 16px; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tabs { display: flex; gap: 4px; border-bottom: 1px solid #e4e4e7; margin-bottom: 20px; }
  .tabs button { all: unset; padding: 8px 12px; cursor: pointer; color: var(--text-muted); border-bottom: 2px solid transparent; margin-bottom: -1px; }
  .tabs button.active { color: inherit; font-weight: 500; border-bottom-color: currentColor; }
  .tabs button:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .tabs { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .tabs { border-color: #27272a; }
</style>
