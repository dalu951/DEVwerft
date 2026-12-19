<script lang="ts">
  import { HOOKS_KEY, hooksConsent } from "$lib/harness";
  import { certainty, learning, ruleText, type Insight, type LearningOverview } from "$lib/learn";

  let { repo }: { repo: string } = $props();

  let overview = $state<LearningOverview | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  // Erkenntnis, deren Regeltext gerade bearbeitet wird.
  let editing = $state<string | null>(null);
  let draft = $state("");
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
          ? "Die Agenten lernen ab jetzt mit. Dafür sind die automatischen Prüfungen beim Arbeiten eingeschaltet; bereits eingerichtete Agenten bekommen sie über „Einrichtung“."
          : "Die Agenten lernen ab der nächsten Sitzung aus der Arbeit mit."
        : "Lernen pausiert. Übernommene Regeln gelten weiter.";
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
      notice = "Als Regel übernommen. Alle Agenten halten sich ab jetzt daran.";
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
      notice = "Gilt jetzt für alle Projekte.";
    });
  }

  function addOwn() {
    run(async () => {
      await learning.adopt(repo, null, ownRule);
      ownRule = "";
      await load();
      notice = "Regel hinzugefügt.";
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
  <h1>Gelernt</h1>
  {#if overview}
    <label class="switch">
      <input type="checkbox" role="switch" checked={overview.enabled} onchange={toggle} disabled={busy} />
      Aus der Arbeit lernen
    </label>
  {/if}
</header>
<p class="muted intro">
  Die Agenten merken sich, wie in diesem Projekt gearbeitet wird. Was du bestätigst, wird zur Regel in der
  <code>AGENTS.md</code> und gilt für alle Agenten.
</p>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if overview}
  <h2>Neue Erkenntnisse</h2>
  {#if overview.problem}
    <section class="card empty"><p class="muted">{overview.problem}</p></section>
  {:else if overview.insights.length === 0}
    <section class="card empty">
      <p class="muted">
        {overview.enabled
          ? "Noch nichts Neues. Erkenntnisse erscheinen hier, sobald die Agenten in diesem Projekt gearbeitet haben."
          : "Schalte „Aus der Arbeit lernen“ ein, damit die Agenten Erkenntnisse sammeln."}
      </p>
    </section>
  {:else}
    <div class="insights">
      {#each overview.insights as insight (insight.id)}
        {@const c = certainty(insight.confidence)}
        <section class="card insight" aria-label={insight.action}>
          <div class="row top">
            <div class="text">
              {#if insight.trigger}<span class="when">{insight.trigger}</span>{/if}
              <strong>{insight.action}</strong>
            </div>
            <div class="row badges">
              {#if insight.scope === "global"}<span class="ui-badge ui-neutral">alle Projekte</span>{/if}
              <span class={`ui-badge ui-${c.tone}`} title={`${Math.round(insight.confidence * 100)} %`}>{c.label}</span>
            </div>
          </div>
          {#if editing === insight.id}
            <label class="edit">Regeltext
              <textarea rows="2" bind:value={draft}></textarea>
            </label>
            <div class="row">
              <button class="primary" onclick={() => adopt(insight)} disabled={busy || !draft.trim()}>Übernehmen</button>
              <button class="secondary" onclick={() => (editing = null)} disabled={busy}>Abbrechen</button>
            </div>
          {:else}
            <div class="row">
              <button class="primary" onclick={() => startAdopt(insight)} disabled={busy}>Als Regel übernehmen …</button>
              {#if insight.scope === "project"}
                <button class="secondary" onclick={() => share(insight)} disabled={busy}>Für alle Projekte</button>
              {/if}
              <button class="secondary" onclick={() => dismiss(insight)} disabled={busy}>Verwerfen</button>
            </div>
          {/if}
        </section>
      {/each}
    </div>
  {/if}

  <h2>Regeln für dieses Projekt</h2>
  <section class="card">
    {#if overview.rules.length}
      <ul class="rules">
        {#each overview.rules as rule (rule.id)}
          <li>
            <span>{rule.text}</span>
            <button class="secondary" onclick={() => removeRule(rule.id)} disabled={busy} aria-label={`Regel entfernen: ${rule.text}`}>Entfernen</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted" style="margin-top: 0">Noch keine gelernten Regeln.</p>
    {/if}
    <form class="row own" onsubmit={(e) => { e.preventDefault(); addOwn(); }}>
      <input type="text" placeholder="Eigene Regel, z. B. Vor jedem Commit die Tests ausführen" bind:value={ownRule} aria-label="Eigene Regel" />
      <button class="secondary" type="submit" disabled={busy || !ownRule.trim()}>Hinzufügen</button>
    </form>
  </section>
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
  .when { font-size: 12px; color: #71717a; }
  .when::before { content: "Wenn: "; font-weight: 600; }
  .badges { gap: 6px; flex-shrink: 0; }
  .edit { display: grid; gap: 4px; font-weight: 500; }
  ul.rules { list-style: none; margin: 0 0 12px; padding: 0; }
  ul.rules li { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 8px 0; border-bottom: 1px solid #f4f4f5; }
  .own input { flex: 1; }
  code { font-size: 12.5px; }
  @media (prefers-color-scheme: dark) {
    ul.rules li { border-color: #27272a; }
    .switch input { background: #3f3f46; }
  }
</style>
