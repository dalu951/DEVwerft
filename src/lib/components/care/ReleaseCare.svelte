<script lang="ts">
  import { bumpLabel, groupLabel, releases, type ChangeGroup, type ReleaseView } from "$lib/care";

  let { repo }: { repo: string } = $props();

  let view = $state<ReleaseView | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const plan = $derived(view?.plan ?? null);
  const groups = $derived.by(() => {
    const map = new Map<ChangeGroup, NonNullable<typeof plan>["entries"]>();
    for (const entry of plan?.entries ?? []) {
      map.set(entry.group, [...(map.get(entry.group) ?? []), entry]);
    }
    return [...map.entries()];
  });

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  async function load() {
    view = await releases.plan(repo);
  }

  function create() {
    if (!plan) return;
    const tag = plan.tag;
    run(async () => {
      const outcome = await releases.create(repo, tag);
      notice = `${outcome.tag} ist erstellt: Changelog und Versionsnummern committet, Tag gesetzt. Mit „Veröffentlichen“ geht beides zum Dienst.`;
      await load();
    });
  }

  function publish() {
    run(async () => {
      const outcome = await releases.publish(repo);
      notice = outcome.release_url
        ? `${outcome.tag} ist veröffentlicht: ${outcome.release_url}`
        : `${outcome.tag} und ${outcome.branch} sind übertragen. ${outcome.note ?? ""}`;
    });
  }

  run(load);
</script>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if view?.latest && !plan}
  <section class="card publish">
    <div>
      <strong>{view.latest} veröffentlichen</strong>
      <p class="muted">Überträgt den aktuellen Branch und den Tag zu „origin“ und legt beim Dienst eine Release-Seite mit dem Changelog an.</p>
    </div>
    <button class="secondary" onclick={publish} disabled={busy}>Veröffentlichen</button>
  </section>
{/if}

{#if view && !plan}
  <section class="card empty">
    <p><strong>Kein neues Release nötig</strong></p>
    <p class="muted">{view.message}</p>
    <button class="secondary" onclick={() => run(load)} disabled={busy}>Neu prüfen</button>
  </section>
{:else if plan}
  <section class="card summary">
    <div>
      <div class="muted small">Nächstes Release</div>
      <div class="version">{plan.tag}</div>
      <p class="muted">
        {#if plan.previous && plan.bump}
          Seit {plan.previous}: {bumpLabel[plan.bump]}, daher {plan.bump === "major" ? "eine neue Hauptversion" : plan.bump === "minor" ? "eine neue Zwischenversion" : "eine Korrekturversion"}.
        {:else}
          Erstes Release, die Version stammt aus dem Projekt.
        {/if}
      </p>
    </div>
    <div class="actions">
      <button class="secondary" onclick={() => run(load)} disabled={busy}>Neu prüfen</button>
      <button class="primary" onclick={create} disabled={busy}>{plan.tag} erstellen</button>
    </div>
  </section>

  <div class="split-release">
    <section>
      <h2>Änderungen</h2>
      <div class="card notes">
        {#each groups as [group, entries]}
          <h3>{groupLabel[group]}</h3>
          <ul>
            {#each entries as e (e.commit + e.text)}
              <li>{#if e.scope}<strong>{e.scope}:</strong>{" "}{/if}{e.text} <span class="sha">{e.commit}</span></li>
            {/each}
          </ul>
        {:else}
          <p class="muted">Nur Wartung (z. B. Abhängigkeiten, CI). Das Changelog vermerkt „Wartung und kleinere Verbesserungen“.</p>
        {/each}
      </div>
    </section>
    <section>
      <h2>Wird geändert</h2>
      <div class="card">
        <ul class="files-list">
          {#each plan.files as file}<li class="mono">{file}</li>{/each}
        </ul>
        <p class="muted small">Danach entsteht der Commit „chore(release): {plan.tag}“ und der Tag {plan.tag}.</p>
      </div>
    </section>
  </div>
{/if}

<style>
  .publish { display: flex; justify-content: space-between; align-items: center; gap: 24px; margin-bottom: 16px; padding: 14px 20px; }
  .publish p { margin: 2px 0 0; }
  .publish button { white-space: nowrap; }
  .summary { display: flex; justify-content: space-between; align-items: center; gap: 24px; }
  .summary p { margin: 4px 0 0; }
  .version { font-size: 28px; font-weight: 600; letter-spacing: -0.01em; margin: 2px 0; }
  .actions { display: flex; gap: 8px; }
  .actions button { white-space: nowrap; }
  .small { font-size: 12px; }
  .split-release { display: grid; grid-template-columns: 1fr 300px; gap: 16px; align-items: start; }
  .notes h3 { font-size: 13px; margin: 16px 0 6px; }
  .notes h3:first-child { margin-top: 0; }
  .notes ul, .files-list { margin: 0; padding-left: 18px; }
  .notes li { margin: 4px 0; }
  .files-list { list-style: none; padding: 0; }
  .files-list li { padding: 3px 0; }
  .sha { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: #71717a; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
</style>
