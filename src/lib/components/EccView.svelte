<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { healthLabel, nextStep, type EccStatus } from "$lib/ecc";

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
