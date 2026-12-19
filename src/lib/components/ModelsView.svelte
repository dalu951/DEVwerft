<script lang="ts">
  import UsageView from "$lib/components/UsageView.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type { HarnessInfo, HarnessKind } from "$lib/harness";
  import {
    apiName,
    formatTokens,
    fitHint,
    harnessApis,
    harnessLabels,
    models,
    templates,
    type ModelProfile,
    type ModelSettings,
    type Template,
    type Usage,
  } from "$lib/models";

  let settings = $state<ModelSettings>({ profiles: [], use_for: {} });
  let harnesses = $state<HarnessInfo[]>([]);
  let usages = $state<Record<string, Usage | null>>({});
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);

  // Formular
  let showForm = $state(false);
  let editId = $state<string | null>(null);
  let template = $state<Template>(templates[0]);
  let name = $state("");
  let baseUrl = $state("");
  let key = $state("");
  let model = $state("");
  let found = $state<string[]>([]);
  let checked = $state(false);

  // Ein Prüfergebnis gilt nur für die geprüfte Adresse und den geprüften Schlüssel.
  $effect(() => {
    void baseUrl;
    void key;
    checked = false;
  });

  const canProbe = $derived(!!baseUrl.trim() && (!!key.trim() || !!editId));
  const canSave = $derived(!!name.trim() && !!model.trim() && canProbe);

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
    settings = await models.settings();
    harnesses = await invoke<HarnessInfo[]>("harnesses").catch(() => []);
    for (const p of settings.profiles.filter((p) => p.subscription)) {
      models
        .usage(p.id)
        .then((u) => (usages[p.id] = u))
        .catch(() => (usages[p.id] = null));
    }
  }

  function pick(t: Template) {
    template = t;
    if (!editId) {
      name = t.name;
      baseUrl = t.base_url;
    }
    found = [];
    checked = false;
  }

  function openNew() {
    editId = null;
    key = "";
    model = "";
    pick(templates[0]);
    showForm = true;
  }

  function openEdit(p: ModelProfile) {
    editId = p.id;
    template =
      templates.find((t) => (p.subscription ? t.id === "abo" : t.api === p.api && t.id !== "abo")) ?? templates[1];
    name = p.name;
    baseUrl = p.base_url;
    model = p.model;
    key = "";
    found = [];
    checked = false;
    showForm = true;
  }

  function probe() {
    run(async () => {
      const result = await models.probe(template.api, baseUrl, key.trim() || null, editId);
      found = result.models;
      checked = true;
      if (!model && found.length) model = found[0];
      notice = found.length
        ? `Verbunden. ${found.length === 1 ? "1 Modell" : `${found.length} Modelle`} verfügbar.`
        : "Verbunden, aber der Server meldet keine Modelle.";
    });
  }

  function save() {
    run(async () => {
      const saved = await models.save(
        {
          id: editId,
          name,
          api: template.api,
          base_url: baseUrl,
          model,
          subscription: template.subscription,
        },
        key.trim() || null,
      );
      key = "";
      showForm = false;
      await load();
      // Das erste passende Profil wird gleich genutzt, damit es ohne
      // weiteren Klick wirkt.
      for (const h of harnesses) {
        if (h.installed && harnessApis[h.kind].includes(saved.api) && !settings.use_for[h.kind]) {
          await models.useFor(h.kind, saved.id);
        }
      }
      settings = await models.settings();
      notice = `„${saved.name}“ gespeichert.`;
    });
  }

  function remove(p: ModelProfile) {
    run(async () => {
      await models.remove(p.id);
      await load();
      notice = `„${p.name}“ entfernt.`;
    });
  }

  function useFor(harness: HarnessKind, id: string) {
    run(async () => {
      await models.useFor(harness, id || null);
      settings = await models.settings();
    });
  }

  function share(u: Usage): number {
    return u.tokens_included ? Math.min(100, (u.tokens_used / u.tokens_included) * 100) : 0;
  }

  // Installierte Agenten und solche, denen schon ein Modell zugeordnet ist.
  const harnessList = $derived.by(() => {
    if (!harnesses.length) return harnessLabels as HarnessInfo[];
    const shown = harnesses.filter((h) => h.installed || settings.use_for[h.kind]);
    return shown.length ? shown : harnesses;
  });

  run(load);
</script>

<header>
  <h1>Modelle</h1>
  <button class="secondary" onclick={openNew} disabled={busy}>Modell hinzufügen …</button>
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

<UsageView />

{#if showForm || (!busy && settings.profiles.length === 0)}
  <section class="card models-form" aria-label="Modell hinzufügen">
    <h2 style="margin-top: 0">{editId ? "Modell bearbeiten" : "Modell hinzufügen"}</h2>
    <div class="templates" role="radiogroup" aria-label="Art">
      {#each templates as t (t.id)}
        <button
          role="radio"
          aria-checked={template.id === t.id}
          class:selected={template.id === t.id}
          onclick={() => pick(t)}
        >
          <strong>{t.label}</strong>
          <span class="muted">{t.hint}</span>
        </button>
      {/each}
    </div>

    <label>Name
      <input type="text" placeholder="z. B. Qwen auf dem Xeon" bind:value={name} />
    </label>
    <label>Adresse
      <input
        type="text"
        placeholder={template.api === "openai" ? "https://models.example.org/v1" : "https://gateway.example.org"}
        bind:value={baseUrl}
      />
    </label>
    <label>Zugangsschlüssel
      <input
        type="password"
        autocomplete="off"
        placeholder={editId ? "leer lassen, um den gespeicherten zu behalten" : ""}
        bind:value={key}
      />
    </label>
    <div class="row">
      <button class="secondary" onclick={probe} disabled={busy || !canProbe}>Verbindung prüfen</button>
      {#if checked}<span class="badge healthy">erreichbar</span>{/if}
    </div>
    <label>Modell
      {#if found.length}
        <select bind:value={model}>
          {#each found as m (m)}<option value={m}>{m}</option>{/each}
        </select>
      {:else}
        <input type="text" placeholder="z. B. qwen3-coder" bind:value={model} />
      {/if}
    </label>
    <p class="muted" style="margin: 0">
      Der Schlüssel wird nur im Schlüsselbund deines Systems gespeichert. DEVwerft speichert keine Eingaben oder
      Antworten der Modelle.
    </p>
    <div class="row">
      <button class="primary" onclick={save} disabled={busy || !canSave}>Speichern</button>
      {#if settings.profiles.length}
        <button class="secondary" onclick={() => (showForm = false)} disabled={busy}>Abbrechen</button>
      {/if}
    </div>
  </section>
{/if}

{#if settings.profiles.length}
  <h2>Verwendung</h2>
  <section class="card">
    <table class="plain">
      <tbody>
        {#each harnessList as h (h.kind)}
          {@const fitting = settings.profiles.filter((p) => harnessApis[h.kind].includes(p.api))}
          <tr>
            <td>{h.label}</td>
            <td>
              <select
                aria-label={`Modell für ${h.label}`}
                value={settings.use_for[h.kind] ?? ""}
                onchange={(e) => useFor(h.kind, e.currentTarget.value)}
                disabled={busy || harnessApis[h.kind].length === 0}
              >
                <option value="">Eigene Anmeldung von {h.label}</option>
                {#each fitting as p (p.id)}<option value={p.id}>{p.name} · {p.model}</option>{/each}
              </select>
              {#if fitting.length === 0}
                <span class="muted small">{fitHint(h.kind)}</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </section>

  <h2>Deine Modelle</h2>
  <div class="profiles">
    {#each settings.profiles as p (p.id)}
      {@const u = usages[p.id]}
      <section class="card profile">
        <div class="row" style="justify-content: space-between">
          <div class="row" style="gap: 8px">
            <strong>{p.name}</strong>
            {#if p.subscription}<span class="badge abo">Abo</span>{/if}
            <span class="badge neutral">{apiName[p.api]}</span>
          </div>
          <div class="row" style="gap: 6px">
            <button class="secondary" onclick={() => openEdit(p)} disabled={busy}>Bearbeiten</button>
            <button class="secondary" onclick={() => remove(p)} disabled={busy}>Entfernen</button>
          </div>
        </div>
        <dl>
          <dt>Modell</dt><dd>{p.model}</dd>
          <dt>Adresse</dt><dd class="mono">{p.base_url}</dd>
          {#if u}
            <dt>Verbrauch</dt>
            <dd>
              {formatTokens(u.tokens_used)} Tokens{u.tokens_included ? ` von ${formatTokens(u.tokens_included)}` : ""}
              {#if u.plan}<span class="muted"> · {u.plan}</span>{/if}
              {#if u.tokens_included}
                <div class="meter" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(share(u))}>
                  <span style={`width: ${share(u)}%`}></span>
                </div>
              {/if}
              {#if u.period_end}<span class="muted small">Zeitraum bis {u.period_end}</span>{/if}
            </dd>
          {/if}
        </dl>
      </section>
    {/each}
  </div>
{/if}

<style>
  .models-form { display: grid; gap: 12px; max-width: 640px; }
  .models-form label { display: grid; gap: 4px; font-weight: 500; }
  .models-form input[type="password"] {
    font: inherit; border: 1px solid #e4e4e7; border-radius: 8px; padding: 6px 10px; background: inherit; color: inherit;
  }
  .templates { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; }
  .templates button {
    all: unset; display: grid; gap: 4px; padding: 12px; border: 1px solid #e4e4e7; border-radius: 10px; cursor: pointer;
    font-size: 13px;
  }
  .templates button.selected { border-color: #18181b; box-shadow: 0 0 0 1px #18181b; }
  .templates span { font-size: 12px; line-height: 1.4; }
  table.plain { border: 0; }
  table.plain td { border: 0; padding: 6px 0; vertical-align: middle; }
  table.plain td:first-child { width: 160px; font-weight: 500; }
  .profiles { display: grid; gap: 12px; }
  .profile dl { margin-top: 12px; grid-template-columns: 90px 1fr; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; word-break: break-all; }
  .small { font-size: 12px; display: block; margin-top: 4px; }
  .abo { background: #ede9fe; color: #5b21b6; }
  .neutral { background: #f4f4f5; color: #52525b; }
  .meter { height: 6px; border-radius: 999px; background: #f4f4f5; overflow: hidden; margin-top: 6px; max-width: 320px; }
  .meter span { display: block; height: 100%; background: #18181b; }
  @media (prefers-color-scheme: dark) {
    .templates button, .models-form input[type="password"] { border-color: #27272a; }
    .templates button.selected { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
    .neutral, .meter { background: #27272a; color: #d4d4d8; }
    .meter span { background: #fafafa; }
    .abo { background: #2e1065; color: #ddd6fe; }
  }
</style>
