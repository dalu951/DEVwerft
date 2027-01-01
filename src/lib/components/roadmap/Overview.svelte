<script lang="ts">
  // `t` heißt hier oft eine Aufgabe, daher der Übersetzer als `tr`.
  import { formatNumber, t as tr, said } from "#lib/i18n/index.svelte";
  import { setContext } from "svelte";
  import Timeline from "./Timeline.svelte";
  import InlineMd from "./InlineMd.svelte";
  import {
    fmt, healthLabel, kw, weekday, levelLabel, parse, placementLabel, range, relative, statusLabel,
    type Change, type Finding, type Goal, type Level, type NextTask, type Phase, type Roadmap, type Schedule, type Task,
  } from "#lib/roadmap";

  let { project, roadmap, schedule, findings = [], next = [], onanswer, onedit, nextId }: {
    /** Ordner des Projekts, für Links auf Dateien darin. */
    project: string;
    roadmap: Roadmap;
    schedule: Schedule;
    findings?: Finding[];
    next?: NextTask[];
    onanswer?: (index: number, answer: string) => Promise<void>;
    /** Gesetzt, wenn die Roadmap bearbeitbar ist. */
    onedit?: (changes: Change[]) => Promise<void>;
    nextId?: () => Promise<string>;
  } = $props();

  setContext("roadmap-project", () => project);

  // Bearbeiten: Ziele, Stufen-Termine, Aufgaben und Unteraufgaben.
  let goalEdit = $state<{ index: number | null; label: string; date: string; detail: string } | null>(null);
  let taskEdit = $state<{ phase: string; parent: string | null; title: string; hours: number } | null>(null);
  let busy = $state(false);

  async function run(changes: Change[]) {
    if (!onedit) return;
    busy = true;
    try {
      await onedit(changes);
      goalEdit = null;
      taskEdit = null;
    } catch {
      // Fehler zeigt die Ansicht darüber an; das Formular bleibt offen.
    } finally {
      busy = false;
    }
  }
  function saveGoal(e: SubmitEvent) {
    e.preventDefault();
    if (!goalEdit || !goalEdit.label.trim()) return;
    const goal: Goal = {
      label: goalEdit.label.trim(),
      date: goalEdit.date || undefined,
      detail: goalEdit.detail.trim(),
      primary: goalEdit.index === null ? roadmap.goals.length === 0 : roadmap.goals[goalEdit.index].primary,
    };
    run([goalEdit.index === null ? { op: "add_goal", goal } : { op: "update_goal", index: goalEdit.index, goal }]);
  }
  async function saveTask(e: SubmitEvent) {
    e.preventDefault();
    if (!taskEdit || !taskEdit.title.trim() || !nextId) return;
    const id = await nextId();
    run([{
      op: "add_task",
      task: {
        id,
        phase: taskEdit.phase,
        parent: taskEdit.parent ?? undefined,
        title: taskEdit.title.trim(),
        estimate_hours: Math.max(0.5, Number(taskEdit.hours) || 1),
      },
    }]);
  }
  const depth = (t: Task) => {
    let n = 0;
    let p = t.parent;
    while (p && n < 20) {
      n++;
      p = roadmap.tasks.find((x) => x.id === p)?.parent;
    }
    return n;
  };
  const isContainer = (id: string) => roadmap.tasks.some((t) => t.parent === id);
  const leafHours = (id: string): number =>
    roadmap.tasks.filter((t) => t.parent === id).reduce((sum, t) => sum + (isContainer(t.id) ? leafHours(t.id) : t.estimate_hours), 0);
  const rolled = (t: Task) => {
    if (!isContainer(t.id)) return t.status;
    const leaves = roadmap.tasks.filter((x) => !isContainer(x.id) && under(x, t.id));
    if (leaves.every((x) => x.status === "done")) return "done";
    if (leaves.some((x) => x.status === "blocked")) return "blocked";
    if (leaves.some((x) => x.status !== "open")) return "in_progress";
    return "open";
  };
  const under = (t: Task, id: string) => {
    let p = t.parent;
    for (let i = 0; p && i < 20; i++) {
      if (p === id) return true;
      p = roadmap.tasks.find((x) => x.id === p)?.parent;
    }
    return false;
  };

  const today = $derived(schedule.today);
  const f = $derived(schedule.facts);
  const nextStage = $derived(
    schedule.stages.find((s) => (s.forecast ?? s.target ?? "") >= today) ?? schedule.stages[0],
  );

  const sections = $derived(
    [
      ["ziele", tr("ov.sec.ziele"), true],
      ["naechstes", tr("ov.sec.naechstes"), next.length > 0 || findings.length > 0],
      ["zeitplan", tr("ov.sec.zeitplan"), true],
      ["meilensteine", tr("ov.sec.meilensteine"), roadmap.milestones.length > 0],
      ["phasen", tr("ov.sec.phasen"), true],
      ["anforderungen", tr("ov.sec.anforderungen"), roadmap.requirements.length > 0],
      ["entscheidungen", tr("ov.sec.entscheidungen"), roadmap.decisions.length > 0],
      ["risiken", tr("ov.sec.risiken"), roadmap.risks.length > 0],
      ["leitlinien", tr("ov.sec.leitlinien"), roadmap.guardrails.length > 0],
      ["verlauf", tr("ov.sec.verlauf"), roadmap.history.length > 0],
    ].filter((s) => s[2]) as [string, string, boolean][],
  );

  function jump(id: string) {
    document.getElementById(`rm-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  const phaseDates = (id: string) => schedule.phases.find((p) => p.id === id);
  const phaseTasks = (id: string) => roadmap.tasks.filter((t) => t.phase === id);
  const phaseState = (p: Phase) => {
    const d = phaseDates(p.id);
    if (!d) return { label: tr("ov.state.noDate"), cls: "muted" };
    if (d.done) return { label: tr("ov.state.done"), cls: "ok" };
    if (d.to < today) return { label: tr("ov.state.overdue"), cls: "crit" };
    if (d.from <= today) return { label: tr("ov.state.running", { percent: Math.round(d.progress * 100) }), cls: "info" };
    return { label: relative(d.from, today), cls: "info" };
  };
  const workdays = (a: string, b: string) => {
    let n = 0;
    for (let d = parse(a); d <= parse(b); d = new Date(d.getTime() + 86_400_000)) {
      const w = d.getUTCDay();
      if (w > 0 && w <= roadmap.capacity.days_per_week) n++;
    }
    return n;
  };
  const stagesInOrder = $derived([
    ...roadmap.stages.map((s) => ({ stage: s, phases: roadmap.phases.filter((p) => p.stage === s.id) })),
    { stage: null, phases: roadmap.phases.filter((p) => !roadmap.stages.some((s) => s.id === p.stage)) },
  ].filter((g) => g.phases.length > 0));
  const levelCls = (l: Level) => ({ high: "crit", medium: "warn", low: "ok" })[l];
  const kindLabel = (kind: string) => (kind === "test" || kind === "support" || kind === "legal" ? tr(`ov.kind.${kind}`) : null);

  let answers = $state<Record<number, string>>({});
  let saving = $state<number | null>(null);
  async function answer(i: number) {
    if (!onanswer || !answers[i]?.trim()) return;
    saving = i;
    try {
      await onanswer(i, answers[i]);
      answers[i] = "";
    } finally {
      saving = null;
    }
  }
</script>

<article class="rm">
  <header class="top">
    {#if roadmap.meta.eyebrow}<p class="eyebrow">{roadmap.meta.eyebrow}</p>{/if}
    <h1>{roadmap.meta.title}</h1>
    {#if roadmap.meta.subtitle}<p class="lede"><InlineMd text={roadmap.meta.subtitle} /></p>{/if}
    <div class="meta">
      {#if roadmap.meta.status}<span class="chip warn">{roadmap.meta.status}</span>{/if}
      {#if roadmap.meta.updated}<span>{tr("ov.status", { date: fmt(roadmap.meta.updated) })}</span>{/if}
      {#if roadmap.meta.owner}<span>{roadmap.meta.owner}</span>{/if}
    </div>
    {#if roadmap.meta.note}<p class="note"><InlineMd text={roadmap.meta.note} /></p>{/if}
    <div class="toc" role="navigation" aria-label={tr("ov.sections")}>
      {#each sections as [id, title] (id)}<button onclick={() => jump(id)}>{title}</button>{/each}
    </div>
  </header>

  <section id="rm-ziele">
    <h2>{tr("ov.sec.ziele")}</h2>
    <div class="goals">
      {#each roadmap.goals as g, gi (gi)}
        {#if goalEdit && goalEdit.index === gi}
          <form class="goal editing" onsubmit={saveGoal}>
            <input type="text" bind:value={goalEdit.label} aria-label={tr("plan.goal")} />
            <input type="date" bind:value={goalEdit.date} aria-label={tr("plan.date")} />
            <textarea bind:value={goalEdit.detail} rows="2" aria-label={tr("plan.description")}></textarea>
            <div class="form-actions">
              <button type="button" class="link danger" onclick={() => run([{ op: "remove_goal", index: gi }])}>{tr("common.remove")}</button>
              <span></span>
              <button type="button" class="secondary" onclick={() => (goalEdit = null)}>{tr("common.cancel")}</button>
              <button class="primary" disabled={busy}>{tr("ov.save")}</button>
            </div>
          </form>
        {:else}
        <div class={["goal", g.primary && "main"]}>
          {#if onedit}<button class="edit" aria-label={tr("ov.editGoal")} onclick={() => (goalEdit = { index: gi, label: g.label, date: g.date ?? "", detail: g.detail })}>{tr("ov.edit")}</button>{/if}
          <p class="eyebrow">{g.label}</p>
          {#if g.date}<p class="date">{weekday(g.date)} {fmt(g.date)}</p>{/if}
          {#if g.detail}<p class="detail"><InlineMd text={g.detail} /></p>{/if}
          {#if g.date}
            <div class="chips">
              <span class={["chip", g.date >= today && "info"]}>{relative(g.date, today)}</span>
              <span class="mono">KW{kw(parse(g.date))}</span>
            </div>
          {/if}
        </div>
        {/if}
      {/each}
      {#if onedit}
        {#if goalEdit && goalEdit.index === null}
          <form class="goal editing" onsubmit={saveGoal}>
            <input type="text" bind:value={goalEdit.label} placeholder={tr("ov.newGoal")} aria-label={tr("plan.goal")} />
            <input type="date" bind:value={goalEdit.date} aria-label={tr("plan.date")} />
            <textarea bind:value={goalEdit.detail} rows="2" placeholder={tr("plan.goalDetail")} aria-label={tr("plan.description")}></textarea>
            <div class="form-actions">
              <span></span><span></span>
              <button type="button" class="secondary" onclick={() => (goalEdit = null)}>{tr("common.cancel")}</button>
              <button class="primary" disabled={busy}>{tr("ov.addGoal")}</button>
            </div>
          </form>
        {:else}
          <button class="goal add" onclick={() => (goalEdit = { index: null, label: "", date: "", detail: "" })}>{tr("plan.addGoal")}</button>
        {/if}
      {/if}
    </div>
    <div class="facts">
      <div>
        <p class="k">{tr("ov.progress")}</p>
        <p class="v">{Math.round(f.progress * 100)} %</p>
        <p class="h">{tr("ov.tasksLeft", { done: f.tasks_done, total: f.tasks_total, hours: Math.round(f.hours_left) })}</p>
      </div>
      {#if nextStage}
        <div>
          <p class="k">{tr("ov.weeksTo", { stage: nextStage.short })}</p>
          <p class="v">{f.weeks_to_next_stage === null ? "–" : formatNumber(f.weeks_to_next_stage, { minimumFractionDigits: 1, maximumFractionDigits: 1 })}</p>
          <p class="h">{tr("ov.forecast", { date: nextStage.forecast ? fmt(nextStage.forecast) : tr("ov.open") })}</p>
        </div>
        <div>
          <p class="k">{tr("ov.reserveIn", { stage: nextStage.short })}</p>
          <p class={["v", nextStage.health === "late" && "late"]}>
            {nextStage.slack_days === null ? "–" : tr("ov.days", { count: nextStage.slack_days })}
          </p>
          <p class="h"><span class={`chip ${nextStage.health}`}>{healthLabel[nextStage.health]}</span>
            {#if nextStage.target} {tr("ov.target", { date: fmt(nextStage.target) })}{/if}</p>
        </div>
      {/if}
      <div>
        <p class="k">{tr("ov.requirements")}</p>
        <p class="v">{f.requirements_total}</p>
        <p class="h">{f.requirements_by_stage.map(([s, n]) => tr("ov.reqIn", { n, stage: roadmap.stages.find((x) => x.id === s)?.short ?? String(s) })).join(", ") || tr("ov.none")}</p>
      </div>
      <div>
        <p class="k">{tr("ov.questions")}</p>
        <p class="v">{f.open_questions}</p>
        <p class="h">{f.blocked_tasks ? tr("ov.blocked", { count: f.blocked_tasks }) : tr("ov.noBlocks")}</p>
      </div>
    </div>
  </section>

  {#if next.length > 0 || findings.length > 0}
    <section id="rm-naechstes">
      <h2>{tr("ov.sec.naechstes")}</h2>
      <p class="sub">{tr("ov.nextSub")}</p>
      <div class="cols2">
        <div>
          {#each next as t (t.id)}
            <div class="next">
              <div class="next-head">
                <strong>{t.title}</strong>
                <span class={["chip", t.resume && "info"]}>{t.resume ? tr("ov.inProgress") : `${t.estimate_hours} h`}</span>
              </div>
              <p class="mono small">{t.id} · {t.phase_name}{t.stage ? ` · ${t.stage}` : ""} · {t.branch}</p>
              {#if t.acceptance.length}<ul>{#each t.acceptance as a, ai (`${ai}:${a}`)}<li>{a}</li>{/each}</ul>{/if}
            </div>
          {:else}
            <p class="muted">{tr("ov.noNext")}</p>
          {/each}
        </div>
        <ul class="findings">
          {#each findings as x, xi (`${xi}:${x.severity}:${x.subject ?? ""}:${x.text}`)}
            <li class={x.severity}><span class="dot"></span>{said(x.text)}</li>
          {:else}
            <li class="ok"><span class="dot"></span>{tr("ov.noFindings")}</li>
          {/each}
        </ul>
      </div>
    </section>
  {/if}

  <section id="rm-zeitplan">
    <h2>{tr("ov.sec.zeitplan")}</h2>
    <p class="sub">{tr("ov.scheduleSub", { hours: roadmap.capacity.hours_per_week, buffer: Math.round(roadmap.capacity.buffer * 100) })}</p>
    <Timeline {roadmap} phases={schedule.phases} {today} onpick={(id) => jump(`phase-${id}`)} />
  </section>

  {#if roadmap.milestones.length}
    <section id="rm-meilensteine">
      <h2>{tr("ov.sec.meilensteine")}</h2>
      <table>
        <thead><tr><th>{tr("ov.colDate")}</th><th>{tr("ov.colCw")}</th><th>{tr("ov.colMilestone")}</th><th class="right">{tr("ov.colDistance")}</th></tr></thead>
        <tbody>
          {#each roadmap.milestones as g, gi (`${gi}:${g.date}:${g.kind}:${g.label}`)}
            <tr class={{ past: g.date < today }}>
              <td class="mono">{weekday(g.date)} {fmt(g.date)}</td>
              <td class="mono">KW{kw(parse(g.date))}</td>
              <td>{#if g.kind === "go_live"}<strong>{g.label}</strong>{:else}{g.label}{/if}</td>
              <td class="right"><span class={["chip", g.date > today && "info", g.date === today && "warn"]}>{relative(g.date, today)}</span></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  <section id="rm-phasen">
    <h2>{tr("ov.sec.phasen")}</h2>
    <p class="sub">{tr("ov.phasesSub")}</p>
    {#each stagesInOrder as group (group.stage?.id ?? "none")}
      <div class="stage-head">
        <div>
          <h3>{group.stage ? group.stage.label || group.stage.short : tr("ov.noStage")}</h3>
          {#if onedit && group.stage}
            {const st = $derived(group.stage)}
            <label class="stage-date">{tr("ov.stageDate")}
              <input type="date" value={st.date ?? ""} disabled={busy}
                onchange={(e) => { const v = (e.currentTarget as HTMLInputElement).value; if (v) run([{ op: "update_stage", id: st.id, date: v }]); }} />
            </label>
          {/if}
        </div>
        {#if group.stage?.detail}<p><InlineMd text={group.stage.detail} /></p>{/if}
      </div>
      {#each group.phases as p (p.id)}
        {const d = $derived(phaseDates(p.id))}
        {const st = $derived(phaseState(p))}
        <div class="phase" id={`rm-phase-${p.id}`}>
          <div class="phase-head">
            <h4>{p.name}</h4>
            <div class="chips">
              {#if kindLabel(p.kind)}<span class="chip">{kindLabel(p.kind)}</span>{/if}
              <span class={`chip ${st.cls}`}>{st.label}</span>
            </div>
          </div>
          {#if d}<p class="mono small muted">{range(d.from, d.to)} · {kw(parse(d.from)) !== kw(parse(d.to)) ? tr("ov.cwRange", { from: kw(parse(d.from)), to: kw(parse(d.to)) }) : tr("ov.cw", { n: kw(parse(d.from)) })} · {tr("ov.workdays", { count: workdays(d.from, d.to) })}</p>{/if}
          <p class="goal-line"><InlineMd text={p.goal} /></p>
          <div class="cols4">
            {#if p.deliverables.length}
              <div><p class="col-h">{tr("ov.deliverables")}</p><ul>{#each p.deliverables as x, xi (`${xi}:${x}`)}<li><InlineMd text={x} /></li>{/each}</ul></div>
            {/if}
            {#if phaseTasks(p.id).length || onedit}
              <div>
                <p class="col-h">{tr("ov.implementation")}</p>
                <ul class="tasks">
                  {#each phaseTasks(p.id) as t (t.id)}
                    {const status = $derived(rolled(t))}
                    <li class={status} style={`padding-left:${depth(t) * 16}px`}>
                      <span class="tick" title={statusLabel[status]}></span>
                      <span class="t-text">{t.title} <span class="mono small muted">{t.id} · {isContainer(t.id) ? leafHours(t.id) : t.estimate_hours} h</span>
                        {#if t.status === "blocked" && t.blocked_reason}<br /><span class="small crit-text">{t.blocked_reason}</span>{/if}</span>
                      {#if onedit}
                        <span class="t-actions">
                          <button class="mini" title={tr("ov.addSubtask")} aria-label={tr("ov.subtaskFor", { id: t.id })} onclick={() => (taskEdit = { phase: p.id, parent: t.id, title: "", hours: 2 })}>+</button>
                          {#if status !== "done"}<button class="mini" title={tr("common.remove")} aria-label={tr("ov.removeTask", { id: t.id })} disabled={busy} onclick={() => run([{ op: "remove_task", id: t.id }])}>×</button>{/if}
                        </span>
                      {/if}
                    </li>
                    {#if taskEdit && taskEdit.parent === t.id}
                      <li class="task-form" style={`padding-left:${(depth(t) + 1) * 16}px`}>
                        <form onsubmit={saveTask}>
                          <input type="text" bind:value={taskEdit.title} placeholder={tr("ov.subtask")} aria-label={tr("ov.subtask")} />
                          <input type="number" min="0.5" step="0.5" bind:value={taskEdit.hours} aria-label={tr("ov.hours")} />
                          <button class="primary" disabled={busy}>OK</button>
                          <button type="button" class="secondary" onclick={() => (taskEdit = null)}>×</button>
                        </form>
                      </li>
                    {/if}
                  {/each}
                  {#if onedit}
                    {#if taskEdit && taskEdit.phase === p.id && taskEdit.parent === null}
                      <li class="task-form">
                        <form onsubmit={saveTask}>
                          <input type="text" bind:value={taskEdit.title} placeholder={tr("ov.newTask")} aria-label={tr("ov.newTask")} />
                          <input type="number" min="0.5" step="0.5" bind:value={taskEdit.hours} aria-label={tr("ov.hours")} />
                          <button class="primary" disabled={busy}>OK</button>
                          <button type="button" class="secondary" onclick={() => (taskEdit = null)}>×</button>
                        </form>
                      </li>
                    {:else}
                      <li><button class="link" onclick={() => (taskEdit = { phase: p.id, parent: null, title: "", hours: 4 })}>{tr("ov.addTask")}</button></li>
                    {/if}
                  {/if}
                </ul>
              </div>
            {/if}
            {#if p.done_when.length}
              <div><p class="col-h">{tr("ov.doneWhen")}</p><ul>{#each p.done_when as x, xi (`${xi}:${x}`)}<li><InlineMd text={x} /></li>{/each}</ul></div>
            {/if}
            {#if p.notes.length || p.depends_on.length}
              <div>
                <p class="col-h">{tr("ov.deps")}</p>
                <ul>
                  {#each p.depends_on as dep, di (`${di}:${dep}`)}<li>{tr("ov.after", { name: roadmap.phases.find((x) => x.id === dep)?.name ?? dep })}</li>{/each}
                  {#each p.notes as x, xi (`${xi}:${x}`)}<li><InlineMd text={x} /></li>{/each}
                </ul>
              </div>
            {/if}
          </div>
        </div>
      {/each}
    {/each}
  </section>

  {#if roadmap.requirements.length}
    <section id="rm-anforderungen">
      <h2>{tr("ov.sec.anforderungen")}</h2>
      <div class="reqs">
        {#each roadmap.requirements as g, gi (`${gi}:${g.title}`)}
          <div class="req-group">
            <h4>{g.title}</h4>
            <ul>
              {#each g.items as r, ri (`${ri}:${r.text}`)}
                <li><span><InlineMd text={r.text} /></span><span class={["chip", r.placement.kind === "stage" && "info"]}>{placementLabel(r.placement, roadmap.stages)}</span></li>
              {/each}
            </ul>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  {#if roadmap.decisions.length}
    <section id="rm-entscheidungen">
      <h2>{tr("ov.sec.entscheidungen")}</h2>
      <table>
        <thead><tr><th>{tr("ov.colQuestion")}</th><th>{tr("ov.colWho")}</th><th>{tr("ov.colUntil")}</th><th>{tr("ov.colConcerns")}</th></tr></thead>
        <tbody>
          {#each roadmap.decisions as q, i (i)}
            <tr class={{ past: !!q.answer }}>
              <td>
                <InlineMd text={q.question} />
                {#if q.answer}
                  <p class="answer">{tr("ov.decided")}{q.decided ? ` ${fmt(q.decided)}` : ""}: {q.answer}</p>
                {:else if onanswer}
                  <form class="answer-form" onsubmit={(e) => { e.preventDefault(); answer(i); }}>
                    <input type="text" placeholder={tr("ov.answerPlaceholder")} bind:value={answers[i]} aria-label={tr("ov.answer")} />
                    <button class="secondary" disabled={saving === i || !answers[i]?.trim()}>{tr("ov.decide")}</button>
                  </form>
                {/if}
              </td>
              <td>{q.owner}</td>
              <td class="mono">{#if q.due}<span class={{ "crit-text": !q.answer && q.due < today }}>{fmt(q.due)}</span>{/if}</td>
              <td>{q.impact}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  {#if roadmap.risks.length}
    <section id="rm-risiken">
      <h2>{tr("ov.sec.risiken")}</h2>
      <table>
        <thead><tr><th>{tr("ov.colRisk")}</th><th>{tr("ov.colProb")}</th><th>{tr("ov.colImpact")}</th><th>{tr("ov.colMeasure")}</th><th>{tr("ov.colWho")}</th></tr></thead>
        <tbody>
          {#each roadmap.risks as r, ri (`${ri}:${r.risk}`)}
            <tr>
              <td><InlineMd text={r.risk} /></td>
              <td><span class={`chip ${levelCls(r.probability)}`}>{levelLabel[r.probability]}</span></td>
              <td><span class={`chip ${levelCls(r.impact)}`}>{levelLabel[r.impact]}</span></td>
              <td><InlineMd text={r.mitigation} /></td>
              <td>{r.owner}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  {#if roadmap.guardrails.length}
    <section id="rm-leitlinien">
      <h2>{tr("ov.sec.leitlinien")}</h2>
      <div class="reqs">
        {#each roadmap.guardrails as g, gi (`${gi}:${g.title}`)}
          <div class="req-group"><h4>{g.title}</h4><ul class="plain">{#each g.items as x, xi (`${xi}:${x}`)}<li><InlineMd text={x} /></li>{/each}</ul></div>
        {/each}
      </div>
      {#if roadmap.sources.length}
        <p class="col-h sources">{tr("ov.sources")}</p>
        <ul class="plain">{#each roadmap.sources as s, si (`${si}:${s}`)}<li><InlineMd text={s} /></li>{/each}</ul>
      {/if}
    </section>
  {/if}

  {#if roadmap.history.length}
    <section id="rm-verlauf">
      <h2>{tr("ov.sec.verlauf")}</h2>
      <ul class="history">
        {#each roadmap.history.slice(-12).reverse() as h, hi (`${hi}:${h.date}:${h.text}`)}
          <li><span class="mono muted">{fmt(h.date)}</span>{h.text}</li>
        {/each}
      </ul>
    </section>
  {/if}
</article>

<style>
  .rm { max-width: 1160px; }
  .rm :global(code) { font-family: ui-monospace, monospace; font-size: 12px; background: #eef2f7; padding: 1px 5px; border-radius: 4px; }
  .top { display: block; margin-bottom: 8px; }
  .eyebrow { font-family: ui-monospace, monospace; font-size: 11px; letter-spacing: 0.12em; text-transform: uppercase; color: var(--text-soft); margin: 0 0 6px; }
  .top h1 { font-size: 34px; letter-spacing: -0.02em; margin: 0 0 10px; }
  .lede { font-size: 15px; line-height: 1.6; max-width: 720px; margin: 0 0 12px; }
  .meta { display: flex; gap: 14px; align-items: center; font-family: ui-monospace, monospace; font-size: 12px; color: var(--text-soft); }
  .note { max-width: 700px; background: var(--surface); border: 1px solid #e4e4e7; border-radius: 10px; padding: 12px 14px; color: var(--text-soft); line-height: 1.55; font-size: 13px; }
  .toc { display: flex; flex-wrap: wrap; gap: 8px; margin: 16px 0 8px; }
  .toc button { all: unset; cursor: pointer; padding: 6px 12px; border: 1px solid #e4e4e7; border-radius: 999px; background: #fff; font-size: 13px; font-weight: 500; }
  .toc button:hover { border-color: #a1a1aa; }
  section { margin-top: 40px; }
  section h2 { font-size: 20px; margin: 0 0 6px; }
  .sub { color: var(--text-soft); margin: 0 0 16px; }
  .goals { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 12px; margin-top: 14px; }
  .goal { background: #fff; border: 1px solid #e4e4e7; border-radius: 12px; padding: 16px 18px; }
  .goal.main { border: 2px solid #1e4f7a; }
  .goal .date { font-size: 22px; font-weight: 700; margin: 0 0 6px; }
  .goal .detail { color: var(--text-soft); line-height: 1.5; margin: 0 0 10px; }
  .chips { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .chip { display: inline-block; font-family: ui-monospace, monospace; font-size: 11px; padding: 2px 8px; border-radius: 999px; border: 1px solid #e4e4e7; background: var(--surface); color: var(--text-soft); white-space: nowrap; }
  .chip.info { background: #e6eef7; border-color: #e6eef7; color: #1e4f7a; }
  .chip.warn, .chip.tight { background: #fdf0d9; border-color: #fdf0d9; color: #9a5b00; }
  .chip.ok, .chip.on_track { background: #e7f5ec; border-color: #e7f5ec; color: #166534; }
  .chip.crit, .chip.late { background: #fde7e7; border-color: #fde7e7; color: #b91c1c; }
  .mono { font-family: ui-monospace, monospace; font-size: 12px; }
  .small { font-size: 11.5px; }
  .facts { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 16px; border-top: 1px solid #e4e4e7; border-bottom: 1px solid #e4e4e7; margin-top: 18px; padding: 14px 0; }
  .facts p { margin: 0; }
  .facts .k { color: var(--text-soft); font-size: 13px; }
  .facts .v { font-family: ui-monospace, monospace; font-size: 22px; font-weight: 700; margin: 6px 0; }
  .facts .v.late { color: var(--err-fg); }
  .facts .h { color: var(--text-soft); font-size: 12px; line-height: 1.5; }
  .cols2 { display: grid; grid-template-columns: 1.3fr 1fr; gap: 16px; align-items: start; }
  .next { background: #fff; border: 1px solid #e4e4e7; border-radius: 10px; padding: 12px 14px; margin-bottom: 8px; }
  .next-head { display: flex; justify-content: space-between; gap: 8px; }
  .next p { margin: 4px 0; }
  .next ul { margin: 6px 0 0; padding-left: 18px; color: var(--text-soft); }
  .findings { list-style: none; margin: 0; padding: 0; background: #fff; border: 1px solid #e4e4e7; border-radius: 10px; }
  .findings li { display: flex; gap: 10px; align-items: baseline; padding: 10px 14px; border-bottom: 1px solid #f4f4f5; line-height: 1.45; }
  .findings li:last-child { border-bottom: 0; }
  .dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: #a1a1aa; transform: translateY(-1px); }
  .findings .critical .dot { background: #b91c1c; }
  .findings .warning .dot { background: #d97706; }
  .findings .ok .dot { background: #16a34a; }
  table { margin-top: 6px; }
  th { font-family: ui-monospace, monospace; font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; }
  .right { text-align: right; }
  tr.past td { color: var(--text-muted); }
  .stage-head { display: grid; grid-template-columns: 280px 1fr; gap: 16px; border-bottom: 2px solid #18181b; padding: 14px 0 10px; margin-top: 18px; }
  .stage-head h3 { margin: 0; font-size: 16px; }
  .stage-head p { margin: 0; color: var(--text-soft); line-height: 1.5; }
  .phase { padding: 18px 0; border-bottom: 1px solid #e4e4e7; scroll-margin-top: 16px; }
  .phase-head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  .phase-head h4 { margin: 0; font-size: 16px; }
  .goal-line { font-size: 14.5px; line-height: 1.55; margin: 8px 0 12px; max-width: 760px; }
  .cols4 { display: grid; grid-template-columns: repeat(auto-fit, minmax(210px, 1fr)); gap: 20px; }
  .col-h { font-family: ui-monospace, monospace; font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-soft); margin: 0 0 6px; }
  .cols4 ul { margin: 0; padding-left: 18px; line-height: 1.5; }
  .cols4 li { margin-bottom: 4px; }
  ul.tasks { list-style: none; padding: 0 !important; }
  ul.tasks li { display: flex; gap: 8px; align-items: baseline; }
  .tick { flex: none; width: 10px; height: 10px; border: 1.5px solid #a1a1aa; border-radius: 3px; transform: translateY(1px); }
  ul.tasks li.done .tick { background: #16a34a; border-color: #16a34a; }
  ul.tasks li.done > span:last-child { color: var(--text-muted); text-decoration: line-through; }
  ul.tasks li.in_progress .tick { border-color: #1e4f7a; background: linear-gradient(90deg, #1e4f7a 50%, transparent 50%); }
  ul.tasks li.blocked .tick { border-color: #b91c1c; background: #fde7e7; }
  .crit-text { color: var(--err-fg); }
  .reqs { display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); gap: 12px; }
  .req-group { background: #fff; border: 1px solid #e4e4e7; border-radius: 10px; padding: 12px 14px; }
  .req-group h4 { margin: 0 0 8px; }
  .req-group ul { list-style: none; margin: 0; padding: 0; }
  .req-group li { display: flex; justify-content: space-between; gap: 10px; padding: 5px 0; border-bottom: 1px solid #f4f4f5; line-height: 1.45; }
  .req-group li:last-child { border-bottom: 0; }
  ul.plain li { display: list-item; border: 0; }
  ul.plain { list-style: disc; padding-left: 18px; }
  .sources { margin-top: 16px; }
  .answer { margin: 6px 0 0; color: var(--ok-fg); font-size: 13px; }
  .answer-form { display: flex; gap: 6px; margin-top: 6px; }
  .answer-form input { flex: 1; }
  .goal { position: relative; }
  .goal .edit { all: unset; position: absolute; top: 10px; right: 12px; font-size: 12px; color: var(--accent); cursor: pointer; }
  .goal.add { all: unset; box-sizing: border-box; border: 1.5px dashed #d4d4d8; border-radius: 12px; display: grid; place-items: center; color: var(--text-muted); cursor: pointer; min-height: 120px; }
  .goal.add:hover { border-color: #a1a1aa; color: inherit; }
  .goal.editing { display: flex; flex-direction: column; gap: 6px; }
  .goal.editing input, .goal.editing textarea, .task-form input, .stage-date input { font: inherit; border: 1px solid #e4e4e7; border-radius: 6px; padding: 5px 8px; background: #fff; color: inherit; }
  .form-actions { display: grid; grid-template-columns: auto 1fr auto auto; gap: 6px; align-items: center; }
  .link { all: unset; cursor: pointer; color: var(--accent); font-size: 13px; }
  .link.danger { color: var(--err-fg); }
  .stage-date { display: flex; align-items: center; gap: 6px; margin-top: 6px; font-size: 12px; color: var(--text-soft); }
  .t-text { flex: 1; }
  .t-actions { display: none; gap: 2px; }
  ul.tasks li:hover .t-actions, ul.tasks li:focus-within .t-actions { display: inline-flex; }
  .mini { all: unset; width: 18px; height: 18px; display: grid; place-items: center; border: 1px solid #e4e4e7; border-radius: 4px; font-size: 12px; cursor: pointer; background: #fff; }
  .task-form form { display: flex; gap: 4px; align-items: center; }
  .task-form input[type="text"] { flex: 1; min-width: 0; }
  .task-form input[type="number"] { width: 56px; }
  .task-form .primary, .task-form .secondary { padding: 4px 8px; }
  .history { list-style: none; padding: 0; margin: 0; }
  .history li { display: flex; gap: 12px; padding: 6px 0; border-bottom: 1px solid #f4f4f5; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .goal, :global(:root:not([data-theme="light"])) .note, :global(:root:not([data-theme="light"])) .toc button, :global(:root:not([data-theme="light"])) .next, :global(:root:not([data-theme="light"])) .findings, :global(:root:not([data-theme="light"])) .req-group, :global(:root:not([data-theme="light"])) .chip { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .stage-head { border-color: #fafafa; }
    :global(:root:not([data-theme="light"])) .eyebrow, :global(:root:not([data-theme="light"])) .sub, :global(:root:not([data-theme="light"])) .lede, :global(:root:not([data-theme="light"])) .goal .detail, :global(:root:not([data-theme="light"])) .facts .k, :global(:root:not([data-theme="light"])) .facts .h, :global(:root:not([data-theme="light"])) .col-h, :global(:root:not([data-theme="light"])) .meta { color: var(--text-muted); }
    :global(:root:not([data-theme="light"])) .rm :global(code) { background: #27272a; }
  }
  :global(:root[data-theme="dark"]) .goal, :global(:root[data-theme="dark"]) .note, :global(:root[data-theme="dark"]) .toc button, :global(:root[data-theme="dark"]) .next, :global(:root[data-theme="dark"]) .findings, :global(:root[data-theme="dark"]) .req-group, :global(:root[data-theme="dark"]) .chip { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .stage-head { border-color: #fafafa; }
  :global(:root[data-theme="dark"]) .eyebrow, :global(:root[data-theme="dark"]) .sub, :global(:root[data-theme="dark"]) .lede, :global(:root[data-theme="dark"]) .goal .detail, :global(:root[data-theme="dark"]) .facts .k, :global(:root[data-theme="dark"]) .facts .h, :global(:root[data-theme="dark"]) .col-h, :global(:root[data-theme="dark"]) .meta { color: var(--text-muted); }
  :global(:root[data-theme="dark"]) .rm :global(code) { background: #27272a; }
</style>
