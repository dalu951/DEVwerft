<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { invoke } from "#lib/tauri";
  import type { ProjectView } from "#lib/projects.svelte";
  import {
    filterSkills,
    homeTargets,
    projectTargets,
    skillOrigins,
    type RemovalPlan,
    type Skill,
    type SkillDetail,
    type SkillFilter,
    type SkillOverview,
  } from "#lib/skills";

  let { project = null }: { project?: ProjectView | null } = $props();

  let scope = $state<"home" | "project">("home");
  let target = $state<string>("claude");
  let query = $state("");
  let filter = $state<SkillFilter>("all");
  let origin = $state("all");

  let overview = $state<SkillOverview | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  /** Skill, an dem gerade gearbeitet wird (Installation oder Entfernen). */
  let busy = $state<string | null>(null);
  let plan = $state<RemovalPlan | null>(null);
  let detail = $state<SkillDetail | null>(null);
  let detailLoading = $state(false);
  let detailOpen = $state<string | null>(null);

  const targets = $derived(scope === "home" ? homeTargets : projectTargets);
  const projectDir = $derived(scope === "project" ? (project?.path ?? null) : null);
  const origins = $derived(overview ? skillOrigins(overview.skills) : []);
  const visible = $derived(overview ? filterSkills(overview.skills, query, filter, origin) : []);
  const installedCount = $derived(overview?.skills.filter((s) => s.installed).length ?? 0);

  function switchScope(next: "home" | "project") {
    if (next === "project" && !project) return;
    scope = next;
    target = next === "home" ? homeTargets[0].id : projectTargets[0].id;
    origin = "all";
    detail = null;
    detailOpen = null;
  }

  async function load() {
    if (scope === "project" && !projectDir) {
      overview = null;
      return;
    }
    loading = true;
    error = null;
    plan = null;
    try {
      overview = await invoke<SkillOverview>("skills_overview", { target, projectDir });
    } catch (err) {
      overview = null;
      error = String(err);
    } finally {
      loading = false;
    }
  }

  async function openDetail(skill: Skill) {
    detailOpen = skill.id;
    detailLoading = true;
    detail = null;
    error = null;
    try {
      detail = await invoke<SkillDetail>("skills_detail", { target, skill: skill.id, projectDir });
    } catch (err) {
      error = String(err);
      detailOpen = null;
    } finally {
      detailLoading = false;
    }
  }

  function closeDetail() {
    detail = null;
    detailOpen = null;
  }

  async function install(skill: Skill) {
    busy = skill.id;
    error = null;
    notice = null;
    try {
      await invoke("skills_install", { target, skill: skill.id, projectDir });
      notice =
        skill.bundled_with.length > 0
          ? t("skills.installedWith", { name: skill.name, others: skill.bundled_with.join(", ") })
          : t("skills.installedOne", { name: skill.name });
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
      plan = await invoke<RemovalPlan>("skills_removal_plan", { target, skill: skill.id, projectDir });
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
      await invoke("skills_remove", { target, skill: current.skill, projectDir });
      notice = t("skills.removed", { name: current.skill.replace(/^skill:/, "") });
      await load();
    } catch (err) {
      error = String(err);
      await load();
    } finally {
      busy = null;
    }
  }

  $effect(() => {
    if (scope === "project" && !project) {
      scope = "home";
      target = homeTargets[0].id;
    }
  });

  $effect(() => {
    void target;
    void projectDir;
    load();
  });
</script>

<header>
  <div>
    <h1>{t("skills.title")}</h1>
    <p class="muted">{t("skills.intro")}</p>
  </div>
  <div class="header-controls">
    <div class="segments" role="tablist" aria-label={t("skills.scopeLabel")}>
      <button role="tab" aria-selected={scope === "home"} class={{ active: scope === "home" }} onclick={() => switchScope("home")}>
        {t("skills.scopeGlobal")}
      </button>
      <button
        role="tab"
        aria-selected={scope === "project"}
        class={{ active: scope === "project" }}
        disabled={!project}
        title={!project ? t("skills.scopeNoProject") : project.name}
        onclick={() => switchScope("project")}
      >
        {t("skills.scopeProject")}
      </button>
    </div>
    <label class="target">
      <span class="muted">{t("skills.agent")}</span>
      <select bind:value={target} disabled={loading || busy !== null}>
        {#each targets as h (h.id)}
          <option value={h.id}>{h.label}</option>
        {/each}
      </select>
    </label>
  </div>
</header>

<div class="toolbar">
  <input
    type="search"
    placeholder={t("skills.search")}
    bind:value={query}
    aria-label={t("skills.searchLabel")}
  />
  {#if origins.length > 1}
    <select bind:value={origin} aria-label={t("skills.originFilter")}>
      <option value="all">{t("skills.originAll")}</option>
      {#each origins as o (o)}
        <option value={o}>{o === "ECC" ? t("skills.standard") : o}</option>
      {/each}
    </select>
  {/if}
  <div class="segments" role="tablist" aria-label={t("skills.filter")}>
    {#each [["all", t("skills.all")], ["installed", t("skills.installedCount", { n: installedCount })], ["available", t("skills.available")]] as [id, label] (id)}
      <button
        role="tab"
        aria-selected={filter === id}
        class={{ active: filter === id }}
        onclick={() => (filter = id as SkillFilter)}>{label}</button
      >
    {/each}
  </div>
</div>

{#if error}
  <p class="banner errors" role="alert"><Pointed text={error} /></p>
{/if}
{#if notice}
  <p class="banner healthy" role="status">{notice}</p>
{/if}

{#if plan}
  <section class="card confirm" aria-label={t("skills.confirmLabel")}>
    <h2>{t("skills.confirmTitle", { name: plan.skill.replace(/^skill:/, "") })}</h2>
    <p>{t("skills.confirmText")}</p>
    {#if plan.also_removed.length > 0}
      <p><strong>{t("skills.alsoRemoved")}</strong> {plan.also_removed.join(", ")}</p>
    {/if}
    <div class="actions">
      <button class="secondary" onclick={() => (plan = null)} disabled={busy !== null}>{t("common.cancel")}</button>
      <button class="danger" onclick={confirmRemove} disabled={busy !== null}>
        {busy ? t("skills.removing") : t("common.remove")}
      </button>
    </div>
  </section>
{/if}

{#if detailOpen}
  <section class="card detail" aria-label={t("skills.details")}>
    <div class="detail-head">
      <div>
        <h2>{detail?.name ?? detailOpen.replace(/^skill:/, "")}</h2>
        {#if detail?.origin}
          <span class="badge neutral">{detail.origin === "ECC" ? t("skills.standard") : detail.origin}</span>
        {/if}
      </div>
      <button class="secondary" onclick={closeDetail}>{t("skills.closeDetails")}</button>
    </div>
    {#if detailLoading}
      <p class="muted">{t("skills.loadingDetails")}</p>
    {:else if detail}
      <p class="description-full">{detail.description}</p>
      {#if detail.module_ids.length > 0}
        <p class="muted bundle">{t("skills.modules", { names: detail.module_ids.join(", ") })}</p>
      {/if}
      {#if detail.body}
        <pre class="skill-body">{detail.body}</pre>
      {:else}
        <p class="muted">{t("skills.noBody")}</p>
      {/if}
    {/if}
  </section>
{/if}

{#if loading && !overview}
  <p class="muted">{t("skills.loading")}</p>
{:else if overview}
  <p class="muted count">{t("skills.count", { shown: visible.length, total: overview.skills.length })}</p>
  <ul class="list">
    {#each visible as skill (skill.id)}
      <li>
        <div class="info">
          <div class="title">
            <button type="button" class="name-btn" onclick={() => openDetail(skill)}>{skill.name}</button>
            {#if skill.installed}<span class="badge healthy">{t("skills.installed")}</span>{/if}
            {#if skill.origin}<span class="badge neutral">{skill.origin === "ECC" ? t("skills.standard") : skill.origin}</span>{/if}
          </div>
          <p class="description">{skill.description}</p>
          {#if skill.bundled_with.length > 0}
            <p class="bundle muted">{t("skills.bundle", { names: skill.bundled_with.join(", ") })}</p>
          {/if}
        </div>
        <div class="row-actions">
          <button class="secondary" onclick={() => openDetail(skill)}>{t("skills.details")}</button>
          {#if skill.installed}
            <button class="secondary" onclick={() => askRemove(skill)} disabled={busy !== null}>
              {busy === skill.id ? "…" : t("common.remove")}
            </button>
          {:else}
            <button class="primary" onclick={() => install(skill)} disabled={busy !== null}>
              {busy === skill.id ? t("skills.installing") : t("skills.install")}
            </button>
          {/if}
        </div>
      </li>
    {:else}
      <li class="empty muted">{t("skills.none")}</li>
    {/each}
  </ul>
{/if}

<style>
  header { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; flex-wrap: wrap; }
  .header-controls { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  h1 { font-size: 22px; margin: 0 0 4px; }
  h2 { font-size: 15px; margin: 0 0 6px; }
  .muted { color: var(--text-muted); margin: 0; }
  .target { display: flex; align-items: center; gap: 8px; }
  select, input[type="search"] {
    font: inherit; color: inherit; background: #fff; border: 1px solid #e4e4e7;
    border-radius: 8px; padding: 7px 10px;
  }
  .toolbar { display: flex; gap: 12px; margin: 20px 0 12px; flex-wrap: wrap; }
  .toolbar input { flex: 1; min-width: 220px; }
  .segments { display: flex; background: #f4f4f5; border-radius: 8px; padding: 3px; gap: 2px; }
  .segments button { all: unset; padding: 4px 10px; border-radius: 6px; cursor: pointer; white-space: nowrap; }
  .segments button:disabled { opacity: 0.45; cursor: default; }
  .segments button.active { background: #fff; box-shadow: 0 1px 2px rgb(0 0 0 / 0.08); font-weight: 500; }
  .count { font-size: 12px; margin-bottom: 8px; }
  .list { list-style: none; margin: 0; padding: 0; background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; }
  .list li { display: flex; align-items: center; gap: 16px; padding: 14px 16px; border-bottom: 1px solid #f4f4f5; }
  .list li:last-child { border-bottom: none; }
  .info { flex: 1; min-width: 0; }
  .title { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .name-btn { all: unset; font-weight: 500; cursor: pointer; }
  .name-btn:hover { text-decoration: underline; }
  .row-actions { display: flex; gap: 8px; align-items: center; }
  .description {
    margin: 4px 0 0; color: var(--text-soft); display: -webkit-box; -webkit-line-clamp: 2;
    line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
  }
  .description-full { margin: 8px 0; color: var(--text-soft); }
  .bundle { font-size: 12px; margin-top: 4px; }
  .detail { display: grid; gap: 8px; }
  .detail-head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .skill-body {
    margin: 8px 0 0; padding: 12px; border-radius: 8px; background: #fafafa; border: 1px solid #e4e4e7;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; line-height: 1.5;
    white-space: pre-wrap; max-height: 360px; overflow: auto;
  }
  .empty { justify-content: center; }
  .badge { display: inline-block; padding: 1px 8px; border-radius: 999px; font-size: 11px; font-weight: 500; }
  .neutral { background: var(--neutral-bg); color: var(--text-soft); }
  .healthy { background: var(--ok-bg); color: var(--ok-fg); }
  .errors { background: var(--err-bg); color: var(--err-fg); }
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
    :global(:root:not([data-theme="light"])) select, :global(:root:not([data-theme="light"])) input[type="search"], :global(:root:not([data-theme="light"])) .list, :global(:root:not([data-theme="light"])) .card, :global(:root:not([data-theme="light"])) .secondary { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .list li { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .segments { background: #27272a; }
    :global(:root:not([data-theme="light"])) .segments button.active { background: #09090b; }
    :global(:root:not([data-theme="light"])) .description, :global(:root:not([data-theme="light"])) .description-full { color: var(--text-muted); }
    :global(:root:not([data-theme="light"])) .skill-body { background: #09090b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .neutral { background: #27272a; color: #d4d4d8; }
    :global(:root:not([data-theme="light"])) .primary { background: #fafafa; color: #09090b; border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .confirm { border-color: #7f1d1d; }
  }
  :global(:root[data-theme="dark"]) select, :global(:root[data-theme="dark"]) input[type="search"], :global(:root[data-theme="dark"]) .list, :global(:root[data-theme="dark"]) .card, :global(:root[data-theme="dark"]) .secondary { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .list li { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .segments { background: #27272a; }
  :global(:root[data-theme="dark"]) .segments button.active { background: #09090b; }
  :global(:root[data-theme="dark"]) .description, :global(:root[data-theme="dark"]) .description-full { color: var(--text-muted); }
  :global(:root[data-theme="dark"]) .skill-body { background: #09090b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .neutral { background: #27272a; color: #d4d4d8; }
  :global(:root[data-theme="dark"]) .primary { background: #fafafa; color: #09090b; border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .confirm { border-color: #7f1d1d; }
</style>
