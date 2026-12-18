<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { healthLabel, nextStep, type EccStatus } from "$lib/ecc";
  import SkillBrowser from "$lib/SkillBrowser.svelte";

  const sections = ["Sitzungen", "Skills", "Git", "Repo-Pflege", "ECC"] as const;
  let active = $state<(typeof sections)[number]>("ECC");

  let status = $state<EccStatus | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);

  async function refresh() {
    loading = true;
    error = null;
    try {
      status = await invoke<EccStatus>("ecc_status");
    } catch (err) {
      error = String(err);
    } finally {
      loading = false;
    }
  }

  refresh();
</script>

<div class="shell">
  <nav aria-label="Hauptbereiche">
    <div class="brand">Devwerft</div>
    {#each sections as section}
      <button class:active={active === section} onclick={() => (active = section)}>{section}</button>
    {/each}
  </nav>

  <main>
    {#if active === "Skills"}
      <SkillBrowser />
    {:else if active !== "ECC"}
      <h1>{active}</h1>
      <p class="muted">Dieser Bereich folgt in den nächsten Schritten.</p>
    {:else}
      <header>
        <h1>ECC-Status</h1>
        <button class="secondary" onclick={refresh} disabled={loading}>
          {loading ? "Prüfe …" : "Erneut prüfen"}
        </button>
      </header>

      {#if error}
        <p class="badge errors" role="alert">{error}</p>
      {:else if status}
        <section class="card">
          <div class="row">
            <span class="badge {status.health}">{healthLabel[status.health]}</span>
            <span>{nextStep(status)}</span>
          </div>
          <dl>
            <dt>Node.js</dt>
            <dd>{status.node.state === "missing" ? "nicht gefunden" : status.node.version}</dd>
            <dt>ECC</dt>
            <dd>
              {#if status.ecc.state === "installed"}{status.ecc.version}
              {:else if status.ecc.state === "not-installed"}nicht installiert
              {:else if status.ecc.state === "unreadable"}nicht lesbar
              {:else}nicht geprüft{/if}
            </dd>
          </dl>
        </section>

        {#if status.ecc.state === "installed" && status.ecc.targets.length > 0}
          <h2>Harnesses</h2>
          <table>
            <thead><tr><th>Harness</th><th>Zustand</th><th>Befunde</th></tr></thead>
            <tbody>
              {#each status.ecc.targets as target}
                <tr>
                  <td>{target.target}</td>
                  <td><span class="badge {target.health}">{healthLabel[target.health]}</span></td>
                  <td>
                    {#each target.issues as issue}<div>{issue.message}</div>{:else}–{/each}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      {:else}
        <p class="muted">Prüfe ECC …</p>
      {/if}
    {/if}
  </main>
</div>

<style>
  :global(body) {
    margin: 0;
    font-family: Inter, system-ui, -apple-system, "Segoe UI", sans-serif;
    font-size: 14px;
    color: #18181b;
    background: #fafafa;
  }
  .shell { display: grid; grid-template-columns: 220px 1fr; min-height: 100vh; }
  nav { display: flex; flex-direction: column; gap: 2px; padding: 16px 12px; border-right: 1px solid #e4e4e7; background: #f4f4f5; }
  .brand { font-weight: 600; font-size: 15px; padding: 4px 10px 16px; }
  nav button { all: unset; padding: 8px 10px; border-radius: 8px; cursor: pointer; }
  nav button:hover { background: #e4e4e7; }
  nav button.active { background: #fff; box-shadow: 0 0 0 1px #e4e4e7; font-weight: 500; }
  main { padding: 32px 40px; max-width: 880px; }
  header { display: flex; align-items: center; justify-content: space-between; }
  h1 { font-size: 22px; margin: 0 0 16px; }
  h2 { font-size: 15px; margin: 32px 0 12px; }
  .muted { color: #71717a; }
  .card { background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; padding: 20px; }
  .row { display: flex; align-items: center; gap: 12px; }
  dl { display: grid; grid-template-columns: 120px 1fr; gap: 8px; margin: 20px 0 0; }
  dt { color: #71717a; }
  dd { margin: 0; font-variant-numeric: tabular-nums; }
  table { width: 100%; border-collapse: collapse; background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; overflow: hidden; }
  th, td { text-align: left; padding: 10px 14px; border-bottom: 1px solid #f4f4f5; vertical-align: top; }
  th { font-weight: 500; color: #71717a; background: #fafafa; }
  .badge { display: inline-block; padding: 2px 10px; border-radius: 999px; font-size: 12px; font-weight: 500; white-space: nowrap; }
  .healthy { background: #dcfce7; color: #166534; }
  .needs-setup, .warnings { background: #fef9c3; color: #854d0e; }
  .errors, .blocked { background: #fee2e2; color: #991b1b; }
  .secondary { border: 1px solid #e4e4e7; background: #fff; border-radius: 8px; padding: 6px 12px; cursor: pointer; }
  .secondary:disabled { opacity: 0.6; cursor: default; }
  @media (prefers-color-scheme: dark) {
    :global(body) { background: #09090b; color: #fafafa; }
    nav { background: #18181b; border-color: #27272a; }
    nav button:hover { background: #27272a; }
    nav button.active { background: #09090b; box-shadow: 0 0 0 1px #27272a; }
    .card, table, .secondary { background: #18181b; border-color: #27272a; color: inherit; }
    th { background: #18181b; }
    th, td { border-color: #27272a; }
  }
</style>
