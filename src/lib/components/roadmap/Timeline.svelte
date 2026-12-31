<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import {
    addDays, fmtShort, iso, kw, monday, parse, type Gate, type Pause, type Phase, type PhaseDates, type Roadmap,
  } from "#lib/roadmap";

  let { roadmap, phases, today, onpick }: {
    roadmap: Roadmap;
    phases: PhaseDates[];
    today: string;
    onpick?: (id: string) => void;
  } = $props();

  const WEEK = 7 * 86_400_000;
  const dated = $derived(
    roadmap.phases
      .map((p) => ({ phase: p, dates: phases.find((d) => d.id === p.id) }))
      .filter((x): x is { phase: Phase; dates: PhaseDates } => !!x.dates),
  );
  const bounds = $derived.by(() => {
    const all = [
      ...dated.flatMap((x) => [x.dates.from, x.dates.to]),
      ...roadmap.milestones.map((g) => g.date),
      ...roadmap.pauses.flatMap((p) => [p.from, p.to]),
      today,
    ].map(parse);
    const lo = monday(new Date(Math.min(...all.map((d) => d.getTime()))));
    const hi = new Date(Math.max(...all.map((d) => d.getTime())));
    const weeks = Math.max(1, Math.ceil((hi.getTime() - lo.getTime() + 1) / WEEK));
    return { lo, weeks };
  });
  const weeks = $derived(Array.from({ length: bounds.weeks }, (_, i) => addDays(bounds.lo, i * 7)));
  // Position in Prozent der Gesamtbreite.
  const pos = (date: string, end = false) =>
    ((parse(date).getTime() - bounds.lo.getTime() + (end ? 86_400_000 : 0)) / (bounds.weeks * WEEK)) * 100;
  const lanes = $derived.by(() => {
    const known = roadmap.lanes.filter((l) => dated.some((x) => x.phase.lane === l.id));
    const rest = dated.some((x) => !x.phase.lane || !roadmap.lanes.some((l) => l.id === x.phase.lane));
    return rest ? [...known, { id: "", label: t("timeline.other") }] : known;
  });
  const inLane = (lane: string) =>
    dated.filter((x) => (lane ? x.phase.lane === lane : !roadmap.lanes.some((l) => l.id === x.phase.lane)));
  const stageClass = (p: Phase) => `s${Math.min(p.stage ?? 1, 3)}`;
  const gateLeft = (g: Gate) => pos(g.date) + 100 / (bounds.weeks * 14);
  const pauseStyle = (p: Pause) => `left:${pos(p.from)}%;width:${pos(p.to, true) - pos(p.from)}%`;
</script>

<div class="timeline" style={`--weeks:${bounds.weeks}`}>
  <div class="row head">
    <div class="label">{t("timeline.week")}</div>
    <div class="track weeks">
      {#each weeks as w (w.getTime())}
        <div class={["week", iso(monday(parse(today))) === iso(w) && "now"]}>
          <span>{t("timeline.cw", { n: kw(w) })}</span><small>{fmtShort(iso(w))}</small>
        </div>
      {/each}
    </div>
  </div>
  <div class="row">
    <div class="label">{t("timeline.milestones")}</div>
    <div class="track">
      {#each roadmap.milestones as g, i (`${g.date}:${g.label}:${g.kind}:${i}`)}
        <span class={["gate", g.kind === "go_live" && "golive"]} style={`left:${gateLeft(g)}%`} title={`${g.label} · ${fmtShort(g.date)}`}></span>
      {/each}
    </div>
  </div>
  {#each lanes as lane (lane.id)}
    <div class="row">
      <div class="label">{lane.label}</div>
      <div class="track">
        {#each inLane(lane.id) as { phase, dates } (phase.id)}
          <button
            class={["bar", stageClass(phase), phase.kind, dates.done && "done"]}
            style={`left:${pos(dates.from)}%;width:${Math.max(pos(dates.to, true) - pos(dates.from), 1.2)}%`}
            title={`${phase.name} · ${t("date.range", { from: fmtShort(dates.from), to: fmtShort(dates.to) })}`}
            onclick={() => onpick?.(phase.id)}
          >
            <span class="fill" style={`width:${Math.round(dates.progress * 100)}%`}></span>
            <span class="text">{phase.short || phase.name}</span>
          </button>
        {/each}
      </div>
    </div>
  {/each}
  <div class="overlay">
    <div class="label"></div>
    <div class="track">
      {#each roadmap.pauses as p, i (`${p.from}:${p.to}:${p.label}:${i}`)}
        <div class="pause" style={pauseStyle(p)}><span>{p.label}</span></div>
      {/each}
      {#each roadmap.milestones.filter((g) => g.kind === "go_live") as g, i (`${g.date}:${g.label}:${i}`)}
        <div class="golive-line" style={`left:${gateLeft(g)}%`}></div>
      {/each}
      <div class="today" style={`left:${pos(today) + 100 / (bounds.weeks * 14)}%`}><span>{t("timeline.today")}</span></div>
    </div>
  </div>
</div>
<div class="legend">
  <span><i class="sw s1"></i>{t("timeline.stage", { n: 1 })}</span>
  <span><i class="sw s2"></i>{t("timeline.stage", { n: 2 })}</span>
  <span><i class="sw s3"></i>{t("timeline.stage", { n: 3 })}</span>
  <span><i class="sw test"></i>{t("timeline.test")}</span>
  <span><i class="sw support"></i>{t("timeline.support")}</span>
  <span><i class="sw done"></i>{t("timeline.done")}</span>
  <span><i class="dia"></i>{t("timeline.milestone")}</span>
  <span><i class="dia golive"></i>{t("timeline.golive")}</span>
</div>

<style>
  .timeline { position: relative; border: 1px solid #e4e4e7; border-radius: 12px; background: #fff; overflow-x: auto; }
  .row, .overlay { display: grid; grid-template-columns: 150px minmax(calc(var(--weeks) * 58px), 1fr); align-items: stretch; gap: 0; }
  .row { border-bottom: 1px solid #f4f4f5; min-height: 44px; }
  .row:last-of-type { border-bottom: 0; }
  .overlay { position: absolute; inset: 0; pointer-events: none; }
  .label { padding: 12px; font-weight: 600; font-size: 13px; border-right: 1px solid #e4e4e7; background: inherit; position: sticky; left: 0; z-index: 2; background: #fff; }
  .overlay .label { border: 0; background: transparent; }
  .overlay .track { background: none; }
  .track { position: relative; background-image: repeating-linear-gradient(90deg, transparent 0, transparent calc(100% / var(--weeks) - 1px), #f4f4f5 calc(100% / var(--weeks) - 1px), #f4f4f5 calc(100% / var(--weeks))); }
  .weeks { display: grid; grid-template-columns: repeat(var(--weeks), 1fr); background: none; }
  .week { padding: 8px 6px; font-family: ui-monospace, monospace; font-size: 11px; display: flex; flex-direction: column; border-left: 1px solid #f4f4f5; }
  .week small { color: var(--text-muted); }
  .week.now { background: var(--err-bg); color: var(--err-fg); }
  .gate { position: absolute; top: 50%; width: 11px; height: 11px; background: #18181b; transform: translate(-50%, -50%) rotate(45deg); border-radius: 2px; }
  .gate.golive { background: #b91c1c; width: 15px; height: 15px; }
  .bar { all: unset; position: absolute; top: 7px; height: 30px; border-radius: 6px; cursor: pointer; overflow: hidden; color: #fff; font-size: 12px; font-weight: 600; box-sizing: border-box; }
  .bar .fill { position: absolute; inset: 0 auto 0 0; background: rgba(255, 255, 255, 0.22); }
  .bar .text { position: relative; display: block; padding: 6px 8px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .bar:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .s1 { background: #1e4f7a; }
  .s2 { background: #5b4b9a; }
  .s3 { background: #1f6b57; }
  .bar.test { background: #fff; color: #1e4f7a; border: 2px solid currentColor; }
  .bar.test.s2 { color: #5b4b9a; }
  .bar.support { background: #ece9f6; color: #5b4b9a; }
  .bar.legal { background: #fff4e0; color: #9a5b00; border: 1px solid #e8b96a; }
  .bar.done { background: #e7f5ec; color: #166534; border: 1px solid #86c99b; }
  .pause { position: absolute; top: 0; bottom: 0; background: repeating-linear-gradient(135deg, rgba(113, 113, 122, 0.12) 0 6px, transparent 6px 12px); }
  .pause span { position: absolute; top: 50px; left: 50%; transform: translateX(-50%); font-size: 11px; color: var(--text-muted); background: var(--surface); padding: 0 4px; }
  .golive-line { position: absolute; top: 44px; bottom: 0; border-left: 2px dashed rgba(185, 28, 28, 0.6); }
  .today { position: absolute; top: 44px; bottom: 0; border-left: 2px solid #b91c1c; }
  .today span { position: absolute; bottom: 2px; left: 4px; font-size: 11px; font-weight: 600; color: var(--err-fg); }
  .legend { display: flex; flex-wrap: wrap; gap: 16px; margin-top: 10px; font-size: 12px; color: var(--text-soft); }
  .legend span { display: inline-flex; align-items: center; gap: 6px; }
  .sw { display: inline-block; width: 22px; height: 10px; border-radius: 3px; }
  .sw.test { background: #fff; border: 2px solid #1e4f7a; }
  .sw.support { background: #ece9f6; }
  .sw.done { background: #e7f5ec; border: 1px solid #86c99b; }
  .dia { display: inline-block; width: 9px; height: 9px; background: #18181b; transform: rotate(45deg); }
  .dia.golive { background: #b91c1c; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .timeline, :global(:root:not([data-theme="light"])) .label { background: #18181b; border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .row, :global(:root:not([data-theme="light"])) .week { border-color: #27272a; }
    :global(:root:not([data-theme="light"])) .pause span { background: #18181b; }
    :global(:root:not([data-theme="light"])) .gate { background: #fafafa; }
  }
  :global(:root[data-theme="dark"]) .timeline, :global(:root[data-theme="dark"]) .label { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .row, :global(:root[data-theme="dark"]) .week { border-color: #27272a; }
  :global(:root[data-theme="dark"]) .pause span { background: #18181b; }
  :global(:root[data-theme="dark"]) .gate { background: #fafafa; }
</style>
