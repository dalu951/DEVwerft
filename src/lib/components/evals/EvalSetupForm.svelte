<script lang="ts">
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import { t, type MessageKey } from "#lib/i18n/index.svelte";
  import { harnessApis, type ModelProfile } from "#lib/models";
  import type { TaskId, TaskInfo } from "#lib/evals";

  interface Row {
    harness: HarnessKind;
    profile: string;
  }

  const ATTEMPT_CHOICES = [1, 3, 5];
  const MAX_ROWS = 6;

  let {
    profiles,
    agentList,
    rows = $bindable(),
    tasks,
    chosen = $bindable(),
    attempts = $bindable(),
    running,
    elsewhere,
    stopping,
    duplicate,
    totalRuns,
    canStart,
    onStart,
    onStop,
    onRefresh,
  }: {
    profiles: ModelProfile[];
    agentList: HarnessInfo[];
    rows: Row[];
    tasks: TaskInfo[];
    chosen: Record<string, boolean>;
    attempts: number;
    running: boolean;
    elsewhere: boolean;
    stopping: boolean;
    duplicate: boolean;
    totalRuns: number;
    canStart: boolean;
    onStart: () => void;
    onStop: () => void;
    onRefresh: () => void;
  } = $props();

  function fitting(kind: HarnessKind): ModelProfile[] {
    return profiles.filter((p) => harnessApis[kind].includes(p.api));
  }

  function addRow() {
    const used = new Set(rows.map((r) => `${r.harness}:${r.profile}`));
    for (const h of agentList) {
      for (const profile of ["", ...fitting(h.kind).map((p) => p.id)]) {
        if (!used.has(`${h.kind}:${profile}`)) {
          rows.push({ harness: h.kind, profile });
          return;
        }
      }
    }
    rows.push({ harness: agentList[0]?.kind ?? "claude", profile: "" });
  }

  function changeAgent(i: number, kind: HarnessKind) {
    const keep = fitting(kind).some((p) => p.id === rows[i].profile);
    rows[i] = { harness: kind, profile: keep ? rows[i].profile : "" };
  }

  function taskTitle(id: TaskId): string {
    return t(`evals.task.${id}.title` as MessageKey);
  }

  function taskDescription(id: TaskId): string {
    return t(`evals.task.${id}.desc` as MessageKey);
  }
</script>

<fieldset disabled={running}>
  <legend>{t("evals.contenders")}</legend>
  <div class="contenders">
    {#each rows as row, i (i)}
      <div class="contender">
        <select aria-label={t("evals.agentN", { n: i + 1 })} value={row.harness} onchange={(e) => changeAgent(i, e.currentTarget.value as HarnessKind)}>
          {#each agentList as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
        </select>
        <select aria-label={t("evals.modelN", { n: i + 1 })} bind:value={rows[i].profile} disabled={harnessApis[row.harness].length === 0}>
          <option value="">{t("evals.ownLogin")}</option>
          {#each fitting(row.harness) as p (p.id)}<option value={p.id}>{p.name} · {p.model}</option>{/each}
        </select>
        <button class="icon-btn" aria-label={t("evals.removeN", { n: i + 1 })} onclick={() => rows.splice(i, 1)} disabled={rows.length <= 1}>×</button>
      </div>
    {/each}
  </div>
  {#if duplicate}<p class="small warn">{t("evals.duplicate")}</p>{/if}
  {#if rows.length < MAX_ROWS}
    <button class="secondary" onclick={addRow}>{t("evals.addContender")}</button>
  {/if}
</fieldset>

<fieldset disabled={running}>
  <legend>{t("evals.tasks")}</legend>
  <div class="tasks">
    {#each tasks as task (task.id)}
      <label class={["task", { on: chosen[task.id] }]}>
        <input type="checkbox" bind:checked={chosen[task.id]} />
        <span>
          <strong>{taskTitle(task.id)}</strong>
          <span class="muted">{taskDescription(task.id)}</span>
        </span>
      </label>
    {/each}
  </div>
</fieldset>

<fieldset disabled={running}>
  <legend>{t("evals.attempts")}</legend>
  <div class="segmented" role="radiogroup" aria-label={t("evals.attempts")}>
    {#each ATTEMPT_CHOICES as n (n)}
      <button role="radio" aria-checked={attempts === n} class={{ selected: attempts === n }} onclick={() => (attempts = n)}>{n}</button>
    {/each}
  </div>
  <p class="small muted">{t("evals.attemptsHint")}</p>
</fieldset>

<div class="row actions">
  {#if running}
    <button class="secondary" onclick={onStop} disabled={stopping}>{stopping ? t("evals.stopping") : t("evals.stop")}</button>
  {:else}
    <button class="primary" onclick={onStart} disabled={!canStart}>{t("evals.start")}</button>
    {#if totalRuns}<span class="muted">{t("evals.runs", { count: totalRuns })}</span>{/if}
  {/if}
</div>
{#if elsewhere && !running}
  <p class="notice ok" role="status">
    {t("evals.elsewhere")}
    <button class="secondary" onclick={onRefresh}>{t("evals.refresh")}</button>
  </p>
{/if}

<style>
  fieldset { border: 0; padding: 0; margin: 0; display: grid; gap: 8px; min-width: 0; }
  legend { font-weight: 600; margin-bottom: 8px; padding: 0; }
  .contenders { display: grid; gap: 8px; }
  .contender { display: grid; grid-template-columns: 180px 1fr auto; gap: 8px; align-items: center; }
  .contender select { width: 100%; }
  fieldset > .secondary { justify-self: start; }
  .tasks { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 8px; }
  .task {
    display: grid; grid-template-columns: auto 1fr; gap: 10px; align-items: start; padding: 10px 12px;
    border: 1px solid var(--border); border-radius: 10px; cursor: pointer; font-size: 13px;
  }
  .task.on { border-color: var(--primary-bg); }
  .task span { display: grid; gap: 2px; }
  .task .muted { font-size: 12px; line-height: 1.4; }
  .task input { margin-top: 2px; }
  .segmented { display: inline-flex; border: 1px solid var(--border); border-radius: 8px; overflow: hidden; justify-self: start; }
  .segmented button { all: unset; padding: 6px 18px; cursor: pointer; font-size: 13px; }
  .segmented button + button { border-left: 1px solid var(--border); }
  .segmented button.selected { background: var(--primary-bg); color: var(--primary-fg); }
  .actions { gap: 12px; }
  .small { font-size: 12px; }
  .warn { color: var(--warn-fg); margin: 0; }
  p { margin: 0; }
</style>
