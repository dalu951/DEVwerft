<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Accounts from "#lib/components/Accounts.svelte";
  import UsageView from "#lib/components/UsageView.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { invoke } from "#lib/tauri";
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import SpeechSetup from "#lib/components/SpeechSetup.svelte";
  import LocalModelSetup from "#lib/components/LocalModelSetup.svelte";
  import ModelCheck from "#lib/components/ModelCheck.svelte";
  import { gradeBadge, gradeOf, modelChecks } from "#lib/modelCheck";
  import EvalsView from "#lib/components/EvalsView.svelte";
  import {
    apiName,
    formatTokens,
    fitHint,
    harnessApis,
    harnessLabels,
    models,
    offeredTemplates,
    templates,
    type ModelProfile,
    type ModelSettings,
    type Template,
    type Usage,
  } from "#lib/models";

  let settings = $state<ModelSettings>({ profiles: [], use_for: {} });
  let harnesses = $state<HarnessInfo[]>([]);
  let usages = $state<Record<string, Usage | null>>({});
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  /** Profil, dessen Probe gerade läuft, auch wenn sie vor dem Öffnen begann. */
  let checking = $state<string | null>(null);

  // Formular
  let showForm = $state(false);
  let editId = $state<string | null>(null);
  let template = $state<Template>(offeredTemplates()[0]);
  /** Das bearbeitete Profil gehört zum Abo, dann bleibt diese Art wählbar. */
  let editsAbo = $state(false);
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

  // Ob es ohne Schlüssel geht, entscheidet der Kern an der Adresse.
  const canProbe = $derived(!!baseUrl.trim());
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
    editsAbo = false;
    key = "";
    model = "";
    pick(offeredTemplates()[0]);
    showForm = true;
  }

  /** Ein Server, der auf diesem Rechner schon läuft: nur noch Modell wählen. */
  function openServer(address: string, serverName: string) {
    openNew();
    pick(templates.find((tpl) => tpl.id === "openai") ?? template);
    name = serverName;
    baseUrl = address;
    probe();
  }

  function openEdit(p: ModelProfile) {
    editId = p.id;
    editsAbo = p.subscription;
    template =
      templates.find((tpl) => (p.subscription ? tpl.id === "abo" : tpl.api === p.api && tpl.id !== "abo")) ?? templates[1];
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
        ? t("models.connected", { count: found.length })
        : t("models.connectedNone");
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
      notice = t("models.saved", { name: saved.name });
    });
  }

  function remove(p: ModelProfile) {
    run(async () => {
      await models.remove(p.id);
      await load();
      notice = t("models.removed", { name: p.name });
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

  // Eine Probe läuft weiter, wenn man den Bereich verlässt. Dann hier nachsehen,
  // bis sie fertig ist.
  $effect(() => {
    let timer: ReturnType<typeof setInterval> | undefined;
    let gone = false;
    modelChecks
      .running()
      .then((id) => {
        if (!id || checking || gone) return;
        checking = id;
        timer = setInterval(async () => {
          if (await modelChecks.running().catch(() => null)) return;
          clearInterval(timer);
          checking = null;
          settings = await models.settings();
        }, 2000);
      })
      .catch(() => {});
    return () => {
      gone = true;
      clearInterval(timer);
    };
  });
</script>

<header>
  <h1>{t("models.title")}</h1>
  <button class="secondary" onclick={openNew} disabled={busy}>{t("models.add")}</button>
</header>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

<UsageView />

<Accounts
  {settings}
  onChanged={async () => {
    settings = await models.settings();
  }}
/>

<LocalModelSetup {harnesses} profiles={settings.profiles} onChanged={load} onUseServer={openServer} />

<section class="ui-card speech" aria-labelledby="speech-title">
  <h2 id="speech-title">{t("speech.title")}</h2>
  <SpeechSetup />
</section>

{#if showForm || (!busy && settings.profiles.length === 0)}
  <section class="card models-form" aria-label={t("models.addTitle")}>
    <h2 style="margin-top: 0">{editId ? t("models.editTitle") : t("models.addTitle")}</h2>
    <div class="templates" role="radiogroup" aria-label={t("models.kind")}>
      {#each offeredTemplates(editsAbo) as tpl (tpl.id)}
        <button
          role="radio"
          aria-checked={template.id === tpl.id}
          class={{ selected: template.id === tpl.id }}
          onclick={() => pick(tpl)}
        >
          <strong>{tpl.label}</strong>
          <span class="muted">{tpl.hint}</span>
        </button>
      {/each}
    </div>

    <label>{t("models.name")}
      <input type="text" placeholder={t("models.namePlaceholder")} bind:value={name} />
    </label>
    <label>{t("models.address")}
      <input
        type="text"
        placeholder={template.api === "openai" ? "https://models.example.org/v1" : "https://gateway.example.org"}
        bind:value={baseUrl}
      />
    </label>
    <label>{t("models.key")}
      <input
        type="password"
        autocomplete="off"
        placeholder={editId ? t("models.keepKey") : t("models.noKey")}
        bind:value={key}
      />
    </label>
    <div class="row">
      <button class="secondary" onclick={probe} disabled={busy || !canProbe}>{t("models.probe")}</button>
      {#if checked}<span class="badge healthy">{t("models.reachable")}</span>{/if}
    </div>
    <label>{t("models.model")}
      {#if found.length}
        <select bind:value={model}>
          {#each found as m (m)}<option value={m}>{m}</option>{/each}
        </select>
      {:else}
        <input type="text" placeholder={t("models.modelPlaceholder")} bind:value={model} />
      {/if}
    </label>
    <p class="muted" style="margin: 0">
      {t("models.privacy")}
    </p>
    <div class="row">
      <button class="primary" onclick={save} disabled={busy || !canSave}>{t("models.save")}</button>
      {#if settings.profiles.length}
        <button class="secondary" onclick={() => (showForm = false)} disabled={busy}>{t("common.cancel")}</button>
      {/if}
    </div>
  </section>
{/if}

{#if settings.profiles.length}
  <h2>{t("models.usage")}</h2>
  <section class="card">
    <table class="plain">
      <tbody>
        {#each harnessList as h (h.kind)}
          {const fitting = $derived(settings.profiles.filter((p) => harnessApis[h.kind].includes(p.api)))}
          {const used = $derived(settings.profiles.find((p) => p.id === settings.use_for[h.kind]))}
          <tr>
            <td>{h.label}</td>
            <td>
              <select
                aria-label={t("models.modelFor", { name: h.label })}
                value={settings.use_for[h.kind] ?? ""}
                onchange={(e) => useFor(h.kind, e.currentTarget.value)}
                disabled={busy || harnessApis[h.kind].length === 0}
              >
                <option value="">{t("models.ownLogin", { name: h.label })}</option>
                {#each fitting as p (p.id)}<option value={p.id}>{p.name} · {p.model}</option>{/each}
              </select>
              {#if fitting.length === 0}
                <span class="muted small">{fitHint(h.kind)}</span>
              {/if}
              {#if used && !used.check}
                <span class="muted small">{t("modelCheck.usedNone")}</span>
              {:else if used?.check && gradeOf(used.check) === "bad"}
                <span class="used-bad small">{t("modelCheck.usedBad")}</span>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </section>

  <h2>{t("models.yours")}</h2>
  <div class="profiles">
    {#each settings.profiles as p (p.id)}
      {const u = $derived(usages[p.id])}
      <section class="card profile">
        <div class="row" style="justify-content: space-between">
          <div class="row" style="gap: 8px">
            <strong>{p.name}</strong>
            {#if p.subscription}<span class="badge abo">{t("models.abo")}</span>{/if}
            <span class="badge neutral">{apiName[p.api]}</span>
            {#if p.check}
              <span class="ui-badge {gradeBadge[gradeOf(p.check)]}">{t(`modelCheck.grade.${gradeOf(p.check)}`)}</span>
            {:else}
              <span class="badge neutral">{t("modelCheck.none")}</span>
            {/if}
          </div>
          <div class="row" style="gap: 6px">
            <button class="secondary" onclick={() => openEdit(p)} disabled={busy}>{t("models.edit")}</button>
            <button class="secondary" onclick={() => remove(p)} disabled={busy}>{t("common.remove")}</button>
          </div>
        </div>
        <dl>
          <dt>{t("models.model")}</dt><dd>{p.model}</dd>
          <dt>{t("models.address")}</dt><dd class="mono">{p.base_url}</dd>
          {#if u}
            <dt>{t("models.consumption")}</dt>
            <dd>
              {u.tokens_included ? t("models.tokensOf", { used: formatTokens(u.tokens_used), included: formatTokens(u.tokens_included) }) : t("models.tokens", { used: formatTokens(u.tokens_used) })}
              {#if u.plan}<span class="muted"> · {u.plan}</span>{/if}
              {#if u.tokens_included}
                <div class="meter" role="meter" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(share(u))}>
                  <span style={`width: ${share(u)}%`}></span>
                </div>
              {/if}
              {#if u.period_end}<span class="muted small">{t("models.periodUntil", { date: u.period_end })}</span>{/if}
            </dd>
          {/if}
        </dl>
        <ModelCheck
          profile={p}
          running={checking}
          onRunning={(id) => (checking = id)}
          onDone={async () => {
            settings = await models.settings();
          }}
        />
      </section>
    {/each}
  </div>
{/if}

<EvalsView profiles={settings.profiles} {harnesses} />

<style>
  .speech { margin: 16px 0; }
  .speech h2 { margin: 0 0 10px; }
  .models-form { display: grid; gap: 12px; max-width: 640px; }
  .models-form label { display: grid; gap: 4px; font-weight: 500; }
  .models-form input[type="password"] {
    font: inherit; border: 1px solid #e4e4e7; border-radius: 8px; padding: 6px 10px; background: inherit; color: inherit;
  }
  .templates { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 8px; }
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
  .used-bad { color: var(--err-fg); }
  .abo { background: #ede9fe; color: #5b21b6; }
  .neutral { background: var(--neutral-bg); color: var(--text-soft); }
  .meter { height: 6px; border-radius: 999px; background: #f4f4f5; overflow: hidden; margin-top: 6px; max-width: 320px; }
  .meter span { display: block; height: 100%; background: #18181b; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .templates button, :global(:root:not([data-theme="light"])) .models-form input[type="password"] { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .templates button.selected { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
    :global(:root:not([data-theme="light"])) .neutral, :global(:root:not([data-theme="light"])) .meter { background: #27272a; color: #d4d4d8; }
    :global(:root:not([data-theme="light"])) .meter span { background: #fafafa; }
    :global(:root:not([data-theme="light"])) .abo { background: #2e1065; color: #ddd6fe; }
  }
  :global(:root[data-theme="dark"]) .templates button, :global(:root[data-theme="dark"]) .models-form input[type="password"] { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .templates button.selected { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
  :global(:root[data-theme="dark"]) .neutral, :global(:root[data-theme="dark"]) .meter { background: #27272a; color: #d4d4d8; }
  :global(:root[data-theme="dark"]) .meter span { background: #fafafa; }
  :global(:root[data-theme="dark"]) .abo { background: #2e1065; color: #ddd6fe; }
</style>
