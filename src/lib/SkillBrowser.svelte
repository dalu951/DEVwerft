<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import {
    filterSkills,
    homeTargets,
    type RemovalPlan,
    type Skill,
    type SkillFilter,
    type SkillOverview,
  } from "$lib/skills";

  let target = $state<string>("claude");
  let query = $state("");
  let filter = $state<SkillFilter>("all");

  let overview = $state<SkillOverview | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  /** Skill, an dem gerade gearbeitet wird (Installation oder Entfernen). */
  let busy = $state<string | null>(null);
  let plan = $state<RemovalPlan | null>(null);

  const visible = $derived(overview ? filterSkills(overview.skills, query, filter) : []);
  const installedCount = $derived(overview?.skills.filter((s) => s.installed).length ?? 0);

  async function load() {
    loading = true;
    error = null;
    plan = null;
    try {
      overview = await invoke<SkillOverview>("skills_overview", { target });
    } catch (err) {
      overview = null;
      error = String(err);
    } finally {
      loading = false;
    }
  }

  async function install(skill: Skill) {
    busy = skill.id;
    error = null;
    notice = null;
    try {
      await invoke("skills_install", { target, skill: skill.id });
      notice =
        skill.bundled_with.length > 0
          ? `${skill.name} ist installiert, zusammen mit ${skill.bundled_with.join(", ")}.`
          : `${skill.name} ist installiert.`;
      await load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  async function askRemove(skill: Skill) {
    busy = skill.id;
    error = null;
    notice = null;
    try {
      plan = await invoke<RemovalPlan>("skills_removal_plan", { target, skill: skill.id });
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  async function confirmRemove() {
    if (!plan) return;
    const current = plan;
    busy = current.skill;
    error = null;
    try {
      await invoke("skills_remove", { target, skill: current.skill });
      notice = `${current.skill.replace(/^skill:/, "")} ist entfernt.`;
      await load();
    } catch (err) {
      error = String(err);
      await load();
    } finally {
      busy = null;
    }
  }

  $effect(() => {
    void target;
    load();
  });
</script>

<header>
  <div>
    <h1>Skills</h1>
    <p class="muted">
      Aus dem ECC-Katalog{overview?.ecc_version ? ` · ECC ${overview.ecc_version}` : ""} ·
      installiert und entfernt über ecc-universal
    </p>
  </div>
  <label class="target">
    <span class="muted">Harness</span>
    <select bind:value={target} disabled={loading || busy !== null}>
      {#each homeTargets as t}
        <option value={t.id}>{t.label}</option>
      {/each}
    </select>
  </label>
</header>

<div class="toolbar">
  <input
    type="search"
    placeholder="Skills durchsuchen, z. B. tdd, rust, security"
    bind:value={query}
    aria-label="Skills durchsuchen"
  />
  <div class="segments" role="tablist" aria-label="Filter">
    {#each [["all", "Alle"], ["installed", `Installiert (${installedCount})`], ["available", "Verfügbar"]] as [id, label]}
      <button
        role="tab"
        aria-selected={filter === id}
        class:active={filter === id}
        onclick={() => (filter = id as SkillFilter)}>{label}</button
      >
    {/each}
  </div>
</div>

{#if error}
  <p class="banner errors" role="alert">{error}</p>
{/if}
{#if notice}
  <p class="banner healthy" role="status">{notice}</p>
{/if}

{#if plan}
  <section class="card confirm" aria-label="Entfernen bestätigen">
    <h2>{plan.skill.replace(/^skill:/, "")} entfernen?</h2>
    <p>
      ECC kann einzelne Skills nicht deinstallieren. Devwerft deinstalliert deshalb ECC für dieses
      Harness und installiert danach alle übrigen Module neu. Eigene Änderungen an ECC-Dateien gehen
      dabei verloren.
    </p>
    {#if plan.also_removed.length > 0}
      <p><strong>Wird mit entfernt:</strong> {plan.also_removed.join(", ")}</p>
    {/if}
    <p class="muted">
      Bleibt installiert: {plan.remaining_modules.join(", ") || "nichts"}{plan.hooks_enabled
        ? " · Hooks bleiben aktiv"
        : ""}
    </p>
    <div class="actions">
      <button class="secondary" onclick={() => (plan = null)} disabled={busy !== null}>Abbrechen</button>
      <button class="danger" onclick={confirmRemove} disabled={busy !== null}>
        {busy ? "Entferne …" : "Entfernen"}
      </button>
    </div>
  </section>
{/if}

{#if loading && !overview}
  <p class="muted">Lade ECC-Katalog …</p>
{:else if overview}
  <p class="muted count">{visible.length} von {overview.skills.length} Skills</p>
  <ul class="list">
    {#each visible as skill (skill.id)}
      <li>
        <div class="info">
          <div class="title">
            <span class="name">{skill.name}</span>
            {#if skill.installed}<span class="badge healthy">Installiert</span>{/if}
            {#if skill.origin}<span class="badge neutral">{skill.origin}</span>{/if}
          </div>
          <p class="description">{skill.description}</p>
          {#if skill.bundled_with.length > 0}
            <p class="bundle muted">Im Paket mit {skill.bundled_with.join(", ")}</p>
          {/if}
        </div>
        {#if skill.installed}
          <button class="secondary" onclick={() => askRemove(skill)} disabled={busy !== null}>
            {busy === skill.id ? "…" : "Entfernen"}
          </button>
        {:else}
          <button class="primary" onclick={() => install(skill)} disabled={busy !== null}>
            {busy === skill.id ? "Installiere …" : "Installieren"}
          </button>
        {/if}
      </li>
    {:else}
      <li class="empty muted">Keine Skills gefunden.</li>
    {/each}
  </ul>
{/if}

<style>
  header { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; }
  h1 { font-size: 22px; margin: 0 0 4px; }
  h2 { font-size: 15px; margin: 0 0 8px; }
  .muted { color: #71717a; margin: 0; }
  .target { display: flex; align-items: center; gap: 8px; }
  select, input[type="search"] {
    font: inherit; color: inherit; background: #fff; border: 1px solid #e4e4e7;
    border-radius: 8px; padding: 7px 10px;
  }
  .toolbar { display: flex; gap: 12px; margin: 20px 0 12px; }
  .toolbar input { flex: 1; }
  .segments { display: flex; background: #f4f4f5; border-radius: 8px; padding: 3px; gap: 2px; }
  .segments button { all: unset; padding: 4px 10px; border-radius: 6px; cursor: pointer; white-space: nowrap; }
  .segments button.active { background: #fff; box-shadow: 0 1px 2px rgb(0 0 0 / 0.08); font-weight: 500; }
  .count { font-size: 12px; margin-bottom: 8px; }
  .list { list-style: none; margin: 0; padding: 0; background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; }
  .list li { display: flex; align-items: center; gap: 16px; padding: 14px 16px; border-bottom: 1px solid #f4f4f5; }
  .list li:last-child { border-bottom: none; }
  .info { flex: 1; min-width: 0; }
  .title { display: flex; align-items: center; gap: 8px; }
  .name { font-weight: 500; }
  .description {
    margin: 4px 0 0; color: #52525b; display: -webkit-box; -webkit-line-clamp: 2;
    line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
  }
  .bundle { font-size: 12px; margin-top: 4px; }
  .empty { justify-content: center; }
  .badge { display: inline-block; padding: 1px 8px; border-radius: 999px; font-size: 11px; font-weight: 500; }
  .neutral { background: #f4f4f5; color: #52525b; }
  .healthy { background: #dcfce7; color: #166534; }
  .errors { background: #fee2e2; color: #991b1b; }
  .banner { padding: 10px 14px; border-radius: 8px; margin: 0 0 12px; white-space: pre-wrap; }
  .card { background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; padding: 20px; margin-bottom: 16px; }
  .confirm { border-color: #fecaca; }
  .confirm p { margin: 0 0 8px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 12px; }
  button.primary, button.secondary, button.danger {
    font: inherit; border-radius: 8px; padding: 6px 12px; cursor: pointer; white-space: nowrap;
  }
  .primary { background: #18181b; color: #fff; border: 1px solid #18181b; }
  .secondary { background: #fff; color: inherit; border: 1px solid #e4e4e7; }
  .danger { background: #dc2626; color: #fff; border: 1px solid #dc2626; }
  button:disabled { opacity: 0.6; cursor: default; }
  @media (prefers-color-scheme: dark) {
    select, input[type="search"], .list, .card, .secondary { background: #18181b; border-color: #27272a; }
    .list li { border-color: #27272a; }
    .segments { background: #27272a; }
    .segments button.active { background: #09090b; }
    .description { color: #a1a1aa; }
    .neutral { background: #27272a; color: #d4d4d8; }
    .primary { background: #fafafa; color: #09090b; border-color: #fafafa; }
    .confirm { border-color: #7f1d1d; }
  }
</style>
