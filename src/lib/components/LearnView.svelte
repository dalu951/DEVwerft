<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import { HOOKS_KEY, hooksConsent } from "#lib/harness";
  import { certainty, learning, ruleText, type Insight, type LearningOverview } from "#lib/learn";

  let { repo }: { repo: string } = $props();

  let overview = $state<LearningOverview | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  // Erkenntnis, deren Regeltext gerade bearbeitet wird.
  let editing = $state<string | null>(null);
  let draft = $state("");
  let editingRule = $state<string | null>(null);
  let ruleDraft = $state("");
  let rawFile = $state<string | null>(null);
  let ownRule = $state("");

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
    overview = await learning.overview(repo);
    if (rawFile !== null) {
      rawFile = await learning.rawFile(repo).catch(() => null);
    }
  }

  async function loadRaw() {
    rawFile = await learning.rawFile(repo).catch(() => "");
  }

  function toggle() {
    if (!overview) return;
    const next = !overview.enabled;
    run(async () => {
      await learning.setEnabled(next);
      // Gelernt wird über die automatischen Prüfungen beim Arbeiten.
      const hooksWereOff = next && !hooksConsent();
      if (hooksWereOff) globalThis.localStorage?.setItem(HOOKS_KEY, "true");
      await load();
      notice = next
        ? hooksWereOff
          ? t("learn.onHooks")
          : t("learn.on")
        : t("learn.off");
    });
  }

  function startAdopt(insight: Insight) {
    editing = insight.id;
    draft = ruleText(insight);
  }

  function adopt(insight: Insight) {
    run(async () => {
      await learning.adopt(repo, insight.id, draft);
      editing = null;
      await load();
      notice = t("learn.adopted");
    });
  }

  function dismiss(insight: Insight) {
    run(async () => {
      await learning.dismiss(repo, insight.id);
      await load();
    });
  }

  function share(insight: Insight) {
    run(async () => {
      await learning.share(repo, insight.id);
      await load();
      notice = t("learn.shared");
    });
  }

  function addOwn() {
    run(async () => {
      await learning.adopt(repo, null, ownRule);
      ownRule = "";
      await load();
      notice = t("learn.added");
    });
  }

  function startEditRule(id: string, text: string) {
    editingRule = id;
    ruleDraft = text;
  }

  function saveRule(id: string) {
    run(async () => {
      await learning.updateRule(repo, id, ruleDraft);
      editingRule = null;
      await load();
      notice = t("learn.updated");
    });
  }

  function removeRule(id: string) {
    run(async () => {
      await learning.removeRule(repo, id);
      await load();
    });
  }

  run(load);
</script>

<header>
  <h1>{t("learn.title")}</h1>
  {#if overview}
    <label class="switch">
      <input type="checkbox" role="switch" checked={overview.enabled} onchange={toggle} disabled={busy} />
      {t("learn.toggle")}
    </label>
  {/if}
</header>
<p class="muted intro">
  {t("learn.intro", { file: "AGENTS.md" })}
</p>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if overview}
  <h2>{t("learn.new")}</h2>
  {#if overview.problem}
    <section class="card empty"><p class="muted">{said(overview.problem)}</p></section>
  {:else if overview.insights.length === 0}
    <section class="card empty">
      <p class="muted">
        {overview.enabled
          ? t("learn.emptyOn")
          : t("learn.emptyOff")}
      </p>
    </section>
  {:else}
    <div class="insights">
      {#each overview.insights as insight (insight.id)}
        {@const c = certainty(insight.confidence)}
        <section class="card insight" aria-label={insight.action}>
          <div class="row top">
            <div class="text">
              {#if insight.trigger}<span class="when"><strong>{t("learn.when")}</strong> {insight.trigger}</span>{/if}
              <strong>{insight.action}</strong>
            </div>
            <div class="row badges">
              {#if insight.scope === "global"}<span class="ui-badge ui-neutral">{t("learn.allProjects")}</span>{/if}
              <span class={`ui-badge ui-${c.tone}`} title={`${Math.round(insight.confidence * 100)} %`}>{c.label}</span>
            </div>
          </div>
          {#if editing === insight.id}
            <label class="edit">{t("learn.ruleText")}
              <textarea rows="2" bind:value={draft}></textarea>
            </label>
            <div class="row">
              <button class="primary" onclick={() => adopt(insight)} disabled={busy || !draft.trim()}>{t("learn.adopt")}</button>
              <button class="secondary" onclick={() => (editing = null)} disabled={busy}>{t("learn.cancel")}</button>
            </div>
          {:else}
            <div class="row">
              <button class="primary" onclick={() => startAdopt(insight)} disabled={busy}>{t("learn.adoptAs")}</button>
              {#if insight.scope === "project"}
                <button class="secondary" onclick={() => share(insight)} disabled={busy}>{t("learn.share")}</button>
              {/if}
              <button class="secondary" onclick={() => dismiss(insight)} disabled={busy}>{t("learn.dismiss")}</button>
            </div>
          {/if}
        </section>
      {/each}
    </div>
  {/if}

  <h2>{t("learn.rules")}</h2>
  <section class="card">
    {#if overview.rules.length}
      <ul class="rules">
        {#each overview.rules as rule (rule.id)}
          <li>
            {#if editingRule === rule.id}
              <form class="row edit-rule" onsubmit={(e) => { e.preventDefault(); saveRule(rule.id); }}>
                <input type="text" bind:value={ruleDraft} aria-label={t("learn.ruleText")} />
                <button class="primary" type="submit" disabled={busy || !ruleDraft.trim()}>{t("learn.save")}</button>
                <button class="secondary" type="button" onclick={() => (editingRule = null)} disabled={busy}>{t("learn.cancel")}</button>
              </form>
            {:else}
              <span>{rule.text}</span>
              <div class="row rule-actions">
                <button class="secondary" onclick={() => startEditRule(rule.id, rule.text)} disabled={busy}>{t("learn.edit")}</button>
                <button class="secondary" onclick={() => removeRule(rule.id)} disabled={busy} aria-label={t("learn.removeRule", { rule: rule.text })}>{t("learn.remove")}</button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted" style="margin-top: 0">{t("learn.noRules")}</p>
    {/if}
    <form class="row own" onsubmit={(e) => { e.preventDefault(); addOwn(); }}>
      <input type="text" placeholder={t("learn.ownPlaceholder")} bind:value={ownRule} aria-label={t("learn.own")} />
      <button class="secondary" type="submit" disabled={busy || !ownRule.trim()}>{t("learn.add")}</button>
    </form>
  </section>

  <details class="raw" ontoggle={(e) => (e.currentTarget as HTMLDetailsElement).open && loadRaw()}>
    <summary class="muted">{t("learn.rawTitle", { file: "AGENTS.md" })}</summary>
    {#if rawFile === null}
      <p class="muted">{t("common.loading")}</p>
    {:else if rawFile}
      <pre class="raw-body">{rawFile}</pre>
    {:else}
      <p class="muted">{t("learn.rawEmpty")}</p>
    {/if}
  </details>
{/if}

<style>
  .intro { margin: -8px 0 20px; max-width: 720px; line-height: 1.5; }
  .switch { display: flex; align-items: center; gap: 8px; font-weight: 500; cursor: pointer; }
  .switch input { width: 34px; height: 20px; appearance: none; border-radius: 999px; background: #d4d4d8; position: relative; cursor: pointer; margin: 0; transition: background .15s; }
  .switch input::after { content: ""; position: absolute; top: 2px; left: 2px; width: 16px; height: 16px; border-radius: 50%; background: #fff; transition: left .15s; }
  .switch input:checked { background: #16a34a; }
  .switch input:checked::after { left: 16px; }
  .insights { display: grid; gap: 12px; }
  .insight { display: grid; gap: 12px; }
  .top { justify-content: space-between; align-items: flex-start; }
  .text { display: grid; gap: 4px; }
  .when { font-size: 12px; color: var(--text-muted); }
  .badges { gap: 6px; flex-shrink: 0; }
  .edit { display: grid; gap: 4px; font-weight: 500; }
  ul.rules { list-style: none; margin: 0 0 12px; padding: 0; }
  ul.rules li { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 8px 0; border-bottom: 1px solid #f4f4f5; }
  .rule-actions { gap: 6px; flex-shrink: 0; }
  .edit-rule { flex: 1; }
  .edit-rule input { flex: 1; }
  .own input { flex: 1; }
  .raw { margin-top: 18px; }
  .raw summary { cursor: pointer; font-size: 13px; }
  .raw-body {
    margin: 10px 0 0; padding: 12px; border-radius: 8px; background: #fff; border: 1px solid #e4e4e7;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; line-height: 1.5;
    white-space: pre-wrap; max-height: 360px; overflow: auto;
  }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) ul.rules li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .switch input { background: #3f3f46; }
    :global(:root:not([data-theme="light"])) .raw-body { background: #18181b; border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) ul.rules li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .switch input { background: #3f3f46; }
  :global(:root[data-theme="dark"]) .raw-body { background: #18181b; border-color: #27272a; }
</style>
