<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import type { AttachmentDraft } from "#lib/attachments.svelte";
  import type { Autonomy, HarnessInfo, HarnessKind } from "#lib/harness";
  import { PHASES, type LinkedIssue, type NextTask } from "#lib/flow";
  import Attachments from "#lib/components/Attachments.svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import Dictate from "#lib/components/Dictate.svelte";
  import LudmanagerConnect from "./LudmanagerConnect.svelte";

  // Startformular für Feature-Abläufe: Zielbeschreibung, Roadmap-Aufgabe, Issue und Optionen.
  let {
    workdir,
    attached,
    installed,
    tasks,
    openIssues,
    canStart,
    goal = $bindable(),
    selected = $bindable(),
    selectedIssue = $bindable(),
    harness = $bindable(),
    autonomy = $bindable(),
    researchFirst = $bindable(),
    probing = $bindable(),
    publish = $bindable(),
    onStart,
  }: {
    workdir: string;
    attached: AttachmentDraft;
    installed: HarnessInfo[];
    tasks: NextTask[];
    openIssues: LinkedIssue[];
    canStart: boolean;
    goal: string;
    selected: NextTask | null;
    selectedIssue: LinkedIssue | null;
    harness: HarnessKind | null;
    autonomy: Autonomy;
    researchFirst: boolean;
    probing: boolean;
    publish: boolean;
    onStart: () => void;
  } = $props();
</script>

<section class="ui-card start" aria-label={t("flow.describe")}>
  {#if selected}
    <div class="field">
      <span>{t("flow.roadmapTask")}</span>
      <div class="chosen">
        <div>
          <strong>{selected.id} · {selected.title}</strong>
          <p class="ui-muted">
            {selected.phase_name}{selected.stage ? ` · ${selected.stage}` : ""} · {t("home.git.branch")} {selected.branch}
          </p>
        </div>
        <button class="ui-btn small" onclick={() => (selected = null)}>{t("flow.otherTask")}</button>
      </div>
    </div>
  {:else if selectedIssue}
    <div class="field">
      <span>{t("flow.issueTask")}</span>
      <div class="chosen">
        <div>
          <strong>#{selectedIssue.number} · {selectedIssue.title}</strong>
          <p class="ui-muted">
            {t("flow.closesHint", { n: selectedIssue.number })}
            {#if selectedIssue.labels.length} · {selectedIssue.labels.join(", ")}{/if}
          </p>
        </div>
        <button class="ui-btn small" onclick={() => (selectedIssue = null)}>{t("flow.otherTask")}</button>
      </div>
    </div>
  {:else}
    <Attachments draft={attached} {harness}>
      <Dictate bind:value={goal}>
        <label class="field">
          <span>{t("flow.what")}</span>
          <textarea
            class="ui-input"
            rows="3"
            placeholder={t("flow.placeholder")}
            bind:value={goal}
            onkeydown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && canStart) onStart();
            }}
          ></textarea>
        </label>
      </Dictate>
    </Attachments>
    {#if tasks.length > 0}
      <div class="field">
        <span>{t("flow.orNext")}</span>
        <div class="tasks">
          {#each tasks as task (task.id)}
            <button class="task" onclick={() => (selected = task)}>
              <span class="task-head">
                <strong>{task.title}</strong>
                {#if task.resume}<span class="ui-badge ui-warn">{t("home.roadmap.started")}</span>{/if}
              </span>
              <span class="ui-muted">
                {task.id} · {task.phase_name} · {t("flow.estimate", { hours: task.estimate_hours })}
              </span>
            </button>
          {/each}
        </div>
      </div>
    {/if}
    {#if openIssues.length > 0}
      <div class="field">
        <span>{t("flow.orIssue")}</span>
        <div class="tasks">
          {#each openIssues.slice(0, 4) as issue (issue.number)}
            <button class="task" onclick={() => (selectedIssue = issue)}>
              <span class="task-head">
                <strong>{issue.title}</strong>
                <span class="ui-badge ui-neutral">#{issue.number}</span>
              </span>
              {#if issue.labels.length}<span class="ui-muted">{issue.labels.join(", ")}</span>{/if}
            </button>
          {/each}
        </div>
      </div>
    {/if}
  {/if}
  {#if selected || selectedIssue}<Attachments draft={attached} {harness} />{/if}
  <div class="grid">
    <label class="field">
      <span>{t("sessions.agent")}</span>
      <select class="ui-input" bind:value={harness}>
        {#each installed as h (h.kind)}
          <option value={h.kind}>{h.label}</option>
        {/each}
      </select>
    </label>
    <label class="field">
      <span>{t("sessions.autonomy")}</span>
      <select class="ui-input" bind:value={autonomy}>
        <option value="careful">{t("autonomy.careful")}</option>
        <option value="autonomous">{t("autonomy.autonomous")}</option>
      </select>
    </label>
    <CommandNote {harness} project={workdir} {autonomy} />
  </div>
  {#if !selected}
    <label class="toggle research-toggle">
      <input type="checkbox" bind:checked={researchFirst} />
      {t("research.toggle")}
    </label>
    {#if researchFirst}<LudmanagerConnect />{/if}
  {/if}
  <label class="toggle research-toggle" title={t("proof.flowToggleHint")}>
    <input type="checkbox" bind:checked={probing} />
    {t("proof.flowToggle")}
  </label>
  <div class="actions">
    <label class="toggle">
      <input type="checkbox" bind:checked={publish} />
      {t("flow.publish")}
    </label>
    <button class="ui-btn primary" disabled={!canStart} onclick={onStart}>{t("sessions.modeFlow")}</button>
  </div>
  <ol class="preview ui-muted" aria-label={t("flow.steps")}>
    {#if researchFirst && !selected}<li><span class="num">0</span>{t("research.previewStep")}</li>{/if}
    {#each PHASES as p, i (p.id)}
      <li><span class="num">{i + 1}</span>{p.title}</li>
    {/each}
  </ol>
</section>

<style>
  p { margin: 0; }
  .start { display: flex; flex-direction: column; gap: 14px; padding: 18px; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--text-muted); }
  .field textarea { font-size: 14px; color: inherit; resize: vertical; min-height: 76px; }
  .actions { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 4px; }
  .research-toggle { margin: 0; font-size: 13px; line-height: 1.4; align-items: flex-start; }
  .research-toggle input { margin-top: 3px; }
  .toggle { margin-right: auto; display: flex; gap: 8px; align-items: center; font-size: 13px; }
  .preview {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 14px;
    list-style: none;
    padding: 12px 0 0;
    margin: 0;
    border-top: 1px solid var(--border-subtle);
    font-size: 12px;
  }
  .preview li { display: flex; align-items: center; gap: 6px; }
  .num {
    display: inline-grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--neutral-bg);
    font-size: 11px;
  }
  .ui-btn.small { padding: 2px 8px; font-size: 12px; }
  .tasks { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 8px; }
  .task {
    all: unset;
    box-sizing: border-box;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 10px;
    font-size: 12px;
    color: inherit;
  }
  .task:hover, .task:focus-visible { border-color: var(--text); }
  .task strong { font-size: 13px; }
  .task-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .chosen {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    border: 1px solid var(--text);
    border-radius: 10px;
    color: inherit;
    font-size: 13px;
  }
  .chosen p { margin-top: 2px; font-size: 12px; }
</style>
