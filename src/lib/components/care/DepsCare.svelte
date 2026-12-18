<script lang="ts">
  import { deps, ecosystemLabel, type CiPreview, type ForgeFlavor, type ProjectReport } from "$lib/care";

  let { repo }: { repo: string } = $props();

  let reports = $state<ProjectReport[]>([]);
  let preview = $state<CiPreview | null>(null);
  let loaded = $state(false);
  let busy = $state(false);
  let working = $state<string | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const all = $derived(reports.flatMap((r) => r.outdated));
  const compatible = $derived(all.filter((o) => o.kind === "compatible").length);
  const major = $derived(all.filter((o) => o.kind === "major").length);
  const ciOnly = $derived(reports.filter((r) => !r.supported));

  async function run(label: string, action: () => Promise<void>) {
    busy = true;
    working = label;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      working = null;
    }
  }

  async function load() {
    [reports, preview] = await Promise.all([deps.check(repo), deps.ciPreview(repo, null)]);
    loaded = true;
  }

  function update() {
    run("Aktualisiere …", async () => {
      const outcome = await deps.update(repo);
      notice = `Auf dem neuen Branch ${outcome.branch} committet (${outcome.files.join(", ")}). Unter „Dienste“ kannst du daraus einen PR machen.`;
      await load();
    });
  }

  function changeFlavor(event: Event) {
    const flavor = (event.target as HTMLSelectElement).value as ForgeFlavor;
    run("Lade …", async () => {
      preview = await deps.ciPreview(repo, flavor);
    });
  }

  function writeCi() {
    if (!preview) return;
    const flavor = preview.flavor;
    run("Schreibe …", async () => {
      const path = await deps.ciWrite(repo, flavor);
      notice = `${path} angelegt. Committe die Datei, dann übernimmt deine CI die wöchentlichen Updates.`;
      preview = await deps.ciPreview(repo, flavor);
    });
  }

  run("Prüfe Abhängigkeiten …", load);
</script>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

<section class="card summary">
  <div>
    {#if !loaded}
      <strong>{working ?? "Prüfe …"}</strong>
      <p class="muted">Die Paketwerkzeuge des Projekts fragen ihre Verzeichnisse ab.</p>
    {:else if reports.length === 0}
      <strong>Keine Paketverwaltung gefunden</strong>
      <p class="muted">Devwerft erkennt Cargo, npm, pnpm, Yarn, Go, Python, Composer und Bundler.</p>
    {:else if compatible === 0}
      <strong>Alles aktuell</strong>
      <p class="muted">
        {#if major}{major} {major === 1 ? "Paket hat" : "Pakete haben"} eine neue Hauptversion, die bewusst angehoben werden muss.
        {:else}Keine neueren Versionen für die lokal geprüften Projekte.{/if}
      </p>
    {:else}
      <strong>{compatible} {compatible === 1 ? "Aktualisierung" : "Aktualisierungen"} im erlaubten Bereich</strong>
      <p class="muted">
        {#if major}{major} {major === 1 ? "Paket hat" : "Pakete haben"} eine neue Hauptversion, die bewusst angehoben werden muss. {/if}
        Aktualisieren legt einen eigenen Branch mit einem Commit an, dein aktueller Stand bleibt unberührt.
      </p>
    {/if}
  </div>
  <div class="summary-actions">
    <button class="secondary" onclick={() => run("Prüfe Abhängigkeiten …", load)} disabled={busy}>Neu prüfen</button>
    <button class="primary" onclick={update} disabled={busy || compatible === 0}>
      {working === "Aktualisiere …" ? working : "Sicher aktualisieren"}
    </button>
  </div>
</section>

{#each reports.filter((r) => r.supported) as report (report.project.ecosystem + report.project.dir)}
  <h2>{ecosystemLabel[report.project.ecosystem]} <span class="muted dir">/{report.project.dir}</span></h2>
  {#if report.error}
    <div class="notice error">{report.error}</div>
  {:else if report.outdated.length === 0}
    <p class="muted">Aktuell.</p>
  {:else}
    <table class="deps">
      <thead><tr><th>Paket</th><th>Installiert</th><th>Verfügbar</th><th>Art</th></tr></thead>
      <tbody>
        {#each report.outdated as o (o.name + o.kind)}
          <tr>
            <td class="mono">{o.name}</td>
            <td class="mono">{o.current}</td>
            <td class="mono">{o.target}</td>
            <td>
              {#if o.kind === "compatible"}<span class="ui-badge ui-ok">im erlaubten Bereich</span>
              {:else}<span class="ui-badge ui-warn">neue Hauptversion</span>{/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/each}

{#if ciOnly.length}
  <p class="muted ci-only">
    {ciOnly.map((r) => ecosystemLabel[r.project.ecosystem]).join(", ")}: werden über die CI aktualisiert (siehe unten).
  </p>
{/if}

{#if preview}
  <h2>Automatisch über deine CI</h2>
  <section class="card">
    <div class="ci-head">
      <p class="muted">
        Einmal einrichten, danach schlägt dein Git-Dienst jede Woche gebündelte Updates als PR vor. Devwerft selbst muss dafür nicht laufen.
      </p>
      <select aria-label="Git-Dienst" onchange={changeFlavor} value={preview.flavor} disabled={busy}>
        <option value="git-hub">GitHub (Dependabot)</option>
        <option value="other">Gitea, Forgejo, GitLab, Bitbucket (Renovate)</option>
      </select>
    </div>
    <div class="file-head mono">{preview.file.path}</div>
    <pre class="ci">{preview.file.content}</pre>
    <div class="summary-actions" style="justify-content: flex-end; margin-top: 12px">
      {#if preview.exists}<span class="muted">Diese Datei gibt es im Repository schon.</span>{/if}
      <button class="primary" onclick={writeCi} disabled={busy || preview.exists}>Datei anlegen</button>
    </div>
    {#if preview.flavor === "other"}
      <p class="muted small">Renovate läuft als Bot bei deinem Dienst oder als geplanter Job in deiner CI.</p>
    {/if}
  </section>
{/if}

<style>
  .summary { display: flex; justify-content: space-between; align-items: center; gap: 24px; }
  .summary p { margin: 4px 0 0; }
  .summary-actions { display: flex; gap: 8px; align-items: center; flex-shrink: 0; }
  .summary-actions button { white-space: nowrap; }
  table.deps { table-layout: fixed; }
  table.deps th:nth-child(1) { width: 40%; }
  table.deps th:nth-child(2), table.deps th:nth-child(3) { width: 18%; }
  .dir { font-weight: 400; font-size: 13px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .ci-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .ci-head p { margin: 0; max-width: 560px; }
  .file-head { margin-top: 16px; color: #71717a; }
  pre.ci { margin: 6px 0 0; padding: 12px; background: #f4f4f5; border-radius: 8px; overflow: auto; max-height: 260px; font-size: 12px; }
  .ci-only { margin-top: 16px; }
  .small { font-size: 12px; margin: 8px 0 0; }
  @media (prefers-color-scheme: dark) { pre.ci { background: #27272a; } }
</style>
