<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { relativeTime, sync, type BranchInfo, type Leftover, type PullMode, type SyncOutcome, type SyncState } from "#lib/git";

  import Markers from "./Markers.svelte";

  // Abgleich des aktuellen Branches: holen, pullen, pushen, Merge und Rebase.
  let {
    repo,
    status,
    branches,
    busy,
    run,
  }: {
    repo: string;
    status: SyncState;
    branches: BranchInfo[];
    busy: boolean;
    /** Führt eine Aktion aus, zeigt Fehler und lädt danach alles neu. */
    run: (action: () => Promise<string | void>) => void;
  } = $props();

  const MODE_KEY = "devwerft.pullMode";
  let mode = $state<PullMode>((localStorage.getItem(MODE_KEY) as PullMode) ?? "rebase");
  let target = $state("");

  const others = $derived(branches.filter((b) => !b.is_head).map((b) => b.name));
  const targets = $derived(status.upstream && !others.includes(status.upstream) ? [status.upstream, ...others] : others);
  const blocked = $derived(status.operation !== "none");

  $effect(() => {
    if (!targets.includes(target)) target = targets[0] ?? "";
  });

  /** Kurzmeldung; bei Konflikten spricht der Konflikt-Editor für sich. */
  function describe(outcome: SyncOutcome, what: string): string | void {
    switch (outcome.outcome) {
      case "up-to-date":
        return t("sync.upToDate");
      case "conflicts":
      case "markers":
        return;
      case "done":
        return t("sync.done", { what });
    }
  }

  function setMode(value: PullMode) {
    mode = value;
    localStorage.setItem(MODE_KEY, value);
  }

  const fetch = () => run(async () => { await sync.fetch(repo); return t("sync.fetched"); });
  const pull = () => run(async () => describe(await sync.pull(repo, mode), "Pull"));
  const push = () => run(async () => t("sync.pushed", { target: await sync.push(repo) }));
  /** Konfliktzeichen, die dieser Branch mitbrächte. */
  let markers = $state<{ target: string; found: Leftover[] } | null>(null);
  const mergeFrom = (from: string, accepted: Leftover[]) =>
    run(async () => {
      markers = null;
      const outcome = await sync.merge(repo, from, accepted);
      if (outcome.outcome === "markers") markers = { target: from, found: outcome.found };
      return describe(outcome, "Merge");
    });
  const merge = () => mergeFrom(target, []);
  const rebase = () => run(async () => describe(await sync.rebase(repo, target), "Rebase"));
</script>

<section class="card sync" aria-label={t("sync.label")}>
  <div class="status">
    <strong>{status.branch ?? t("sync.noBranch")}</strong>
    {#if status.upstream}
      <span class="muted">{t("sync.tracks", { upstream: status.upstream })}</span>
      <span class={["count", !status.ahead && "zero"]} title={t("sync.aheadHint")}>↑ {status.ahead}</span>
      <span class={["count", !status.behind && "zero"]} title={t("sync.behindHint")}>↓ {status.behind}</span>
      <span class="muted small">
        {status.last_fetch ? t("sync.lastFetch", { when: relativeTime(status.last_fetch) }) : t("sync.neverFetched")}
      </span>
    {:else if status.remote}
      <span class="muted">{t("sync.notOn", { remote: status.remote })}</span>
    {:else}
      <span class="muted">{t("sync.noRemote")}</span>
    {/if}
  </div>
  <div class="actions">
    <button class="secondary" onclick={fetch} disabled={busy || blocked || !status.remote}>{t("sync.fetch")}</button>
    <div class="group" role="group" aria-label="Pull">
      <button class="secondary" onclick={pull} disabled={busy || blocked || !status.upstream}>
        Pull{status.behind ? ` (${status.behind})` : ""}
      </button>
      <select aria-label={t("sync.pullMode")} value={mode} onchange={(e) => setMode((e.target as HTMLSelectElement).value as PullMode)}>
        <option value="rebase">{t("sync.withRebase")}</option>
        <option value="merge">{t("sync.withMerge")}</option>
      </select>
    </div>
    <button class="primary" onclick={push} disabled={busy || blocked || !status.remote || !status.branch}>
      {status.upstream ? `Push${status.ahead ? ` (${status.ahead})` : ""}` : t("sync.publish")}
    </button>
  </div>
  {#if targets.length}
    <div class="integrate">
      <span class="muted small">{t("sync.integrateFrom")}</span>
      <select aria-label={t("sync.integrateLabel")} bind:value={target}>
        {#each targets as name (name)}<option value={name}>{name}</option>{/each}
      </select>
      <button class="secondary" onclick={merge} disabled={busy || blocked || !target}>{t("sync.mergeInto", { branch: status.branch ?? "HEAD" })}</button>
      <button class="secondary" onclick={rebase} disabled={busy || blocked || !target}>{t("sync.rebaseOnto")}</button>
    </div>
  {/if}
  {#if markers && markers.target === target}
    {const { target: from, found } = $derived(markers)}
    <div class="wide"><Markers {found} {busy} onAccept={() => mergeFrom(from, found)} /></div>
  {/if}
</section>

<style>
  .sync { display: grid; grid-template-columns: 1fr auto; gap: 10px 16px; align-items: center; padding: 14px 16px; margin-bottom: 16px; }
  .status { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
  .actions { display: flex; gap: 8px; align-items: center; }
  .group { display: flex; }
  .group button { border-top-right-radius: 0; border-bottom-right-radius: 0; }
  .group select { border-top-left-radius: 0; border-bottom-left-radius: 0; border-left: 0; padding-top: 5px; padding-bottom: 5px; }
  .integrate { grid-column: 1 / -1; display: flex; gap: 8px; align-items: center; flex-wrap: wrap; border-top: 1px solid #e4e4e7; padding-top: 10px; }
  .wide { grid-column: 1 / -1; }
  .count { font-variant-numeric: tabular-nums; font-weight: 600; font-size: 13px; padding: 1px 8px; border-radius: 999px; background: #e0e7ff; color: #3730a3; }
  .count.zero { background: var(--neutral-bg); color: var(--text-subtle); font-weight: 500; }
  .muted { color: var(--text-muted); }
  .small { font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .integrate { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .count { background: #312e81; color: #e0e7ff; }
    :global(:root:not([data-theme="light"])) .count.zero { background: #27272a; color: var(--text-subtle); }
  }
  :global(:root[data-theme="dark"]) .integrate { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .count { background: #312e81; color: #e0e7ff; }
  :global(:root[data-theme="dark"]) .count.zero { background: #27272a; color: var(--text-subtle); }
</style>
