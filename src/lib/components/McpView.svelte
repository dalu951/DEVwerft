<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import type { HarnessInfo, HarnessKind } from "$lib/harness";
  import {
    looksSecret,
    mcp,
    mcpHarnesses,
    splitCommand,
    validName,
    type CatalogEntry,
    type McpOverview,
    type McpScope,
    type ServerOverview,
  } from "$lib/mcp";
  import type { ProjectView } from "$lib/projects.svelte";

  let { project }: { project: ProjectView | null } = $props();

  let overview = $state<McpOverview>({ servers: [], catalog: [] });
  let harnesses = $state<HarnessInfo[]>([]);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let loaded = $state(false);
  let query = $state("");

  // Formular: Katalogeintrag oder eigener Server.
  let form = $state<"catalog" | "custom" | null>(null);
  let entry = $state<CatalogEntry | null>(null);
  let name = $state("");
  let values = $state<Record<string, string>>({});
  let scope = $state<McpScope>("user");
  let targets = $state<HarnessKind[]>([]);
  let kind = $state<"stdio" | "http">("stdio");
  let commandLine = $state("");
  let url = $state("");
  let token = $state("");
  let envRows = $state<{ key: string; value: string; secret: boolean }[]>([]);

  const projectPath = $derived(project?.path ?? null);
  const labels = $derived(
    Object.fromEntries(harnesses.map((h) => [h.kind, h.label])) as Partial<Record<HarnessKind, string>>,
  );
  const available = $derived(
    harnesses.filter((h) => mcpHarnesses.includes(h.kind)).sort((a, b) => Number(b.installed) - Number(a.installed)),
  );
  const installedNames = $derived(new Set(overview.servers.map((s) => s.name)));
  const catalog = $derived.by(() => {
    const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
    return overview.catalog
      .filter((e) => terms.every((t) => `${e.id} ${e.description}`.toLowerCase().includes(t)))
      .sort((a, b) => Number(b.builtin) - Number(a.builtin) || a.id.localeCompare(b.id));
  });

  const canSave = $derived.by(() => {
    if (!validName(name) || targets.length === 0) return false;
    if (form === "catalog") return !!entry && entry.fields.every((f) => (values[f.id] ?? "").trim());
    if (kind === "stdio") return splitCommand(commandLine).length > 0 && envRows.every((r) => !r.key || r.value);
    return /^https?:\/\//.test(url.trim());
  });

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    notice = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function load() {
    const [o, h] = await Promise.all([
      mcp.overview(projectPath),
      harnesses.length ? Promise.resolve(harnesses) : invoke<HarnessInfo[]>("harnesses").catch(() => []),
    ]);
    overview = o;
    harnesses = h;
    loaded = true;
  }

  function defaultTargets(): HarnessKind[] {
    const installed = available.filter((h) => h.installed).map((h) => h.kind);
    return installed.length ? installed : ["claude"];
  }

  function openCatalog(e: CatalogEntry) {
    form = "catalog";
    entry = e;
    name = e.id;
    values = {};
    scope = "user";
    targets = defaultTargets();
  }

  function openCustom() {
    form = "custom";
    entry = null;
    name = "";
    kind = "stdio";
    commandLine = "";
    url = "";
    token = "";
    envRows = [];
    scope = project ? "project" : "user";
    targets = defaultTargets();
  }

  function toggleTarget(k: HarnessKind) {
    targets = targets.includes(k) ? targets.filter((t) => t !== k) : [...targets, k];
  }

  function save() {
    run(async () => {
      const project = scope === "project" ? projectPath : null;
      if (form === "catalog" && entry) {
        await mcp.addCatalog(entry.id, name, values, targets, scope, project);
      } else if (kind === "stdio") {
        const [command, ...args] = splitCommand(commandLine);
        const env: Record<string, string> = {};
        const secretEnv: Record<string, string> = {};
        for (const row of envRows.filter((r) => r.key.trim())) {
          if (row.secret) secretEnv[row.key.trim()] = row.value;
          else env[row.key.trim()] = row.value;
        }
        await mcp.addCustom({ name, transport: { kind: "stdio", command, args, env } }, secretEnv, null, targets, scope, project);
      } else {
        await mcp.addCustom({ name, transport: { kind: "http", url: url.trim(), headers: {} } }, {}, token || null, targets, scope, project);
      }
      const saved = name;
      form = null;
      await load();
      notice = `„${saved}“ ist eingerichtet. Neue Sitzungen können ihn nutzen.`;
    });
  }

  function remove(s: ServerOverview) {
    run(async () => {
      await mcp.remove(s.name, s.placements, projectPath);
      await load();
      notice = `„${s.name}“ entfernt.`;
    });
  }

  /** „Alle Projekte: Claude Code, Codex“ und „Dieses Projekt: …“. */
  function where(s: ServerOverview): string[] {
    return (["user", "project"] as McpScope[])
      .map((scope) => {
        const names = s.placements.filter((p) => p.scope === scope).map((p) => labels[p.harness] ?? p.harness);
        return names.length ? `${scope === "user" ? "Alle Projekte" : "Dieses Projekt"}: ${names.join(", ")}` : "";
      })
      .filter(Boolean);
  }

  function addEnvRow() {
    envRows = [...envRows, { key: "", value: "", secret: false }];
  }

  run(load);
</script>

<header>
  <h1>MCP-Server</h1>
  <button class="secondary" onclick={openCustom} disabled={busy}>Eigenen Server hinzufügen …</button>
</header>
<p class="muted intro">
  Zusätzliche Werkzeuge für deine Agenten, etwa GitHub, Datenbanken oder Dokumentation. Zugangsschlüssel liegen nur
  im Schlüsselbund deines Systems; DEVwerft gibt sie den Agenten beim Start einer Sitzung mit.
</p>

{#if error}<div class="notice error" role="alert" style="white-space: pre-line">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if form}
  <section class="card mcp-form" aria-label="Server einrichten">
    <h2 style="margin-top: 0">{form === "catalog" ? `${entry?.id} einrichten` : "Eigenen Server hinzufügen"}</h2>
    {#if entry?.description}<p class="muted" style="margin: -4px 0 0">{entry.description}</p>{/if}

    <label>Name
      <input type="text" bind:value={name} placeholder="z. B. github" />
      {#if name && !validName(name)}<span class="hint">Nur Buchstaben, Ziffern, - und _.</span>{/if}
    </label>

    {#if form === "catalog" && entry}
      {#each entry.fields as field (field.id)}
        <label>{field.label}
          <input
            type={field.secret ? "password" : "text"}
            autocomplete="off"
            bind:value={values[field.id]}
            placeholder={field.secret ? "wird im Schlüsselbund gespeichert" : ""}
          />
        </label>
      {/each}
    {:else}
      <div class="segmented" role="radiogroup" aria-label="Art">
        <button role="radio" aria-checked={kind === "stdio"} class:selected={kind === "stdio"} onclick={() => (kind = "stdio")}>Programm auf diesem Rechner</button>
        <button role="radio" aria-checked={kind === "http"} class:selected={kind === "http"} onclick={() => (kind = "http")}>Adresse im Netz</button>
      </div>
      {#if kind === "stdio"}
        <label>Befehl
          <input type="text" class="mono" bind:value={commandLine} placeholder="npx -y @modelcontextprotocol/server-memory" />
        </label>
        <div class="env">
          <span class="label">Umgebungsvariablen</span>
          {#each envRows as row, i (i)}
            <div class="row env-row">
              <input type="text" class="mono" placeholder="NAME" bind:value={row.key} oninput={() => (row.secret = row.secret || looksSecret(row.key))} aria-label="Name der Variable" />
              <input type={row.secret ? "password" : "text"} autocomplete="off" placeholder="Wert" bind:value={row.value} aria-label="Wert der Variable" />
              <label class="inline"><input type="checkbox" bind:checked={row.secret} /> geheim</label>
              <button class="icon-btn" onclick={() => (envRows = envRows.filter((_, j) => j !== i))} aria-label="Variable entfernen">×</button>
            </div>
          {/each}
          <button class="link" onclick={addEnvRow}>+ Variable</button>
        </div>
      {:else}
        <label>Adresse
          <input type="text" class="mono" bind:value={url} placeholder="https://mcp.example.com/mcp" />
        </label>
        <label>Zugangsschlüssel (optional)
          <input type="password" autocomplete="off" bind:value={token} placeholder="wird im Schlüsselbund gespeichert" />
        </label>
      {/if}
    {/if}

    <fieldset>
      <legend>Gilt für</legend>
      <label class="inline"><input type="radio" bind:group={scope} value="user" /> alle Projekte</label>
      <label class="inline" class:off={!project}>
        <input type="radio" bind:group={scope} value="project" disabled={!project} />
        {project ? `nur „${project.name}“` : "nur ein Projekt (erst ein Projekt wählen)"}
      </label>
    </fieldset>
    <fieldset>
      <legend>Agenten</legend>
      {#each available as h (h.kind)}
        <label class="inline">
          <input type="checkbox" checked={targets.includes(h.kind)} onchange={() => toggleTarget(h.kind)} />
          {h.label}{#if !h.installed}<span class="muted"> (nicht installiert)</span>{/if}
        </label>
      {/each}
    </fieldset>

    <div class="row">
      <button class="primary" onclick={save} disabled={busy || !canSave}>Einrichten</button>
      <button class="secondary" onclick={() => (form = null)} disabled={busy}>Abbrechen</button>
    </div>
  </section>
{/if}

<h2>Eingerichtet</h2>
{#if overview.servers.length}
  <div class="servers">
    {#each overview.servers as s (s.name)}
      <section class="card server">
        <div class="row top">
          <div class="text">
            <strong>{s.name}</strong>
            <span class="mono muted">{s.summary}</span>
          </div>
          <button class="secondary" onclick={() => remove(s)} disabled={busy}>Entfernen</button>
        </div>
        <div class="row places">
          {#each where(s) as place}<span class="ui-badge ui-neutral">{place}</span>{/each}
          {#if s.secret_vars.length}<span class="ui-badge ui-ok" title="Wert liegt im Schlüsselbund">Schlüssel geschützt</span>{/if}
        </div>
      </section>
    {/each}
  </div>
{:else if loaded}
  <section class="card empty"><p class="muted">Noch keine MCP-Server. Wähle unten einen aus dem Katalog.</p></section>
{/if}

{#if overview.catalog.length}
  <div class="row catalog-head">
    <h2>Katalog</h2>
    <input type="text" placeholder="Suchen …" bind:value={query} aria-label="Katalog durchsuchen" />
  </div>
  <div class="catalog">
    {#each catalog as e (e.id)}
      <section class="card entry">
        <div class="row top">
          <strong>{e.id}</strong>
          {#if installedNames.has(e.id)}<span class="ui-badge ui-ok">eingerichtet</span>
          {:else if e.builtin}<span class="ui-badge ui-neutral">empfohlen</span>{/if}
        </div>
        <p class="muted desc">{e.description}</p>
        <button class="secondary" onclick={() => openCatalog(e)} disabled={busy}>
          {installedNames.has(e.id) ? "Erneut einrichten …" : "Einrichten …"}
        </button>
      </section>
    {/each}
  </div>
{/if}

<style>
  .intro { margin: -8px 0 20px; max-width: 760px; line-height: 1.5; }
  .mcp-form { display: grid; gap: 12px; max-width: 680px; margin-bottom: 8px; }
  .mcp-form > label { display: grid; gap: 4px; font-weight: 500; }
  .mcp-form input[type="password"] { font: inherit; border: 1px solid #e4e4e7; border-radius: 8px; padding: 6px 10px; background: inherit; color: inherit; }
  .hint { font-size: 12px; color: #b45309; font-weight: 400; }
  fieldset { border: 0; padding: 0; margin: 0; display: flex; flex-wrap: wrap; gap: 6px 16px; }
  legend { font-weight: 500; padding: 0; margin-bottom: 6px; width: 100%; }
  label.inline { display: inline-flex; align-items: center; gap: 6px; font-weight: 400; }
  label.off { color: #a1a1aa; }
  .segmented { display: inline-flex; border: 1px solid #e4e4e7; border-radius: 8px; overflow: hidden; width: max-content; }
  .segmented button { all: unset; padding: 6px 12px; cursor: pointer; }
  .segmented button.selected { background: #18181b; color: #fff; }
  .env { display: grid; gap: 6px; }
  .env .label { font-weight: 500; }
  .env-row input[type="text"], .env-row input[type="password"] { flex: 1; min-width: 0; }
  .link { all: unset; color: #2563eb; cursor: pointer; width: max-content; }
  .servers { display: grid; gap: 10px; }
  .server { display: grid; gap: 10px; padding: 16px 20px; }
  .top { justify-content: space-between; align-items: flex-start; }
  .text { display: grid; gap: 4px; min-width: 0; }
  .places { flex-wrap: wrap; gap: 6px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; word-break: break-all; }
  .catalog-head { justify-content: space-between; }
  .catalog-head input { width: 240px; margin-top: 20px; }
  .catalog { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 12px; }
  .entry { display: grid; gap: 8px; align-content: start; padding: 16px; }
  .entry button { justify-self: start; }
  .desc { margin: 0; font-size: 13px; line-height: 1.45; display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  @media (prefers-color-scheme: dark) {
    .mcp-form input[type="password"], .segmented { border-color: #27272a; }
    .segmented button.selected { background: #fafafa; color: #09090b; }
  }
</style>
