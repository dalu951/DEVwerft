<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { relativeTime, type CommitInfo } from "#lib/git";
  import { t } from "#lib/i18n/index.svelte";
  import {
    edgePath,
    insight,
    laneColor,
    laneX,
    LANE,
    PAGE,
    pagesFor,
    ROW,
    visibleRows,
    type GraphRow,
    type GraphScope,
  } from "#lib/insight";

  // Gezeichnet wird nur, was zu sehen ist. So bleiben auch sehr lange Verläufe flüssig.
  let {
    repo,
    stamp,
    selected,
    onOpen,
  }: {
    repo: string;
    /** Ändert sich, wenn neu geladen werden soll. */
    stamp: number;
    selected: string | null;
    onOpen: (commit: CommitInfo) => void;
  } = $props();

  const MAX_REFS = 3;

  let scope = $state<GraphScope>("all");
  let total = $state(0);
  let lanes = $state(0);
  let ready = $state(false);
  let error = $state<string | null>(null);
  let top = $state(0);
  let height = $state(0);
  let version = "";
  const rows = new SvelteMap<number, GraphRow>();
  /** Seiten, die geladen sind oder gerade geladen werden. */
  const asked = new SvelteSet<number>();
  /** Zählt Neuanfänge, damit späte Antworten auf alte Fragen nichts durcheinanderbringen. */
  let round = 0;

  const range = $derived(visibleRows(top, height, total));
  const shown = $derived(Array.from({ length: range[1] - range[0] }, (_, i) => range[0] + i));
  const width = $derived(laneX(Math.max(0, lanes - 1)) + LANE / 2 + 6);

  async function load(page: number) {
    if (asked.has(page)) return;
    asked.add(page);
    const mine = round;
    try {
      const got = await insight.graph(repo, scope, page * PAGE, PAGE);
      if (mine !== round) return;
      if (version && got.version !== version) {
        // Ein Branch hat sich bewegt: Alte und neue Zeilen passen nicht zusammen.
        restart();
        return;
      }
      version = got.version;
      total = got.total;
      lanes = got.lanes;
      got.rows.forEach((row, i) => rows.set(got.offset + i, row));
      error = null;
    } catch (err) {
      if (mine !== round) return;
      asked.delete(page);
      error = String(err);
    }
    ready = true;
  }

  function restart() {
    round++;
    version = "";
    rows.clear();
    asked.clear();
    const wanted = pagesFor(visibleRows(top, height, total));
    for (const page of wanted.length ? wanted : [0]) void load(page);
  }

  $effect(() => {
    void stamp;
    void scope;
    untrack(restart);
  });

  // Beim schnellen Ziehen der Leiste erst laden, wenn sie kurz stillsteht.
  $effect(() => {
    const pages = pagesFor(range);
    const timer = setTimeout(() => pages.forEach((page) => void load(page)), 60);
    return () => clearTimeout(timer);
  });
</script>

<div class="bar">
  <select bind:value={scope} aria-label={t("insight.scope")}>
    <option value="all">{t("insight.all")}</option>
    <option value="head">{t("insight.head")}</option>
  </select>
  <span class="muted">{ready ? t("insight.count", { count: total }) : t("insight.loading")}</span>
</div>
{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

<div
  class="scroller"
  style:height="{Math.min(total * ROW, 480) + 2}px"
  bind:clientHeight={height}
  onscroll={(e) => (top = e.currentTarget.scrollTop)}
>
  <div class="space" style:height="{total * ROW}px">
    {#each shown as index (index)}
      {const row = $derived(rows.get(index))}
      {#if row}
        <button
          class={["row", selected === row.id && "selected"]}
          style:top="{index * ROW}px"
          style:height="{ROW}px"
          style:padding-left="{width}px"
          onclick={() => onOpen(row)}
        >
          <span class="sha">{row.id.slice(0, 7)}</span>
          {#each row.refs.slice(0, MAX_REFS) as ref (ref.kind + ref.name)}
            <span class="ref {ref.kind}">{ref.name}</span>
          {/each}
          {#if row.refs.length > MAX_REFS}
            {const rest = $derived(row.refs.slice(MAX_REFS))}
            <span class="ref" title={t("insight.moreRefs", { count: rest.length, names: rest.map((r) => r.name).join(", ") })}>+{rest.length}</span>
          {/if}
          <span class={["summary", row.merge && "merge"]} title={row.summary}>{row.summary}</span>
          <span class="meta">{row.author} · {relativeTime(row.time)}</span>
        </button>
      {:else}
        <div class="row waiting" style:top="{index * ROW}px" style:height="{ROW}px" style:padding-left="{width}px">
          {t("insight.loading")}
        </div>
      {/if}
    {/each}
    <svg
      class="lines"
      aria-hidden="true"
      style:top="{range[0] * ROW}px"
      {width}
      height={shown.length * ROW}
    >
      {#each shown as index, at (index)}
        {#each rows.get(index)?.edges ?? [] as edge, i (i)}
          <path d={edgePath(edge, at)} stroke={laneColor(edge.color)} />
        {/each}
      {/each}
      {#each shown as index, at (index)}
        {const row = $derived(rows.get(index))}
        {#if row}
          <circle
            cx={laneX(row.lane)}
            cy={at * ROW + ROW / 2}
            r={row.merge ? 3 : 4.5}
            fill={laneColor(row.lane)}
          />
        {/if}
      {/each}
    </svg>
  </div>
</div>

<style>
  .bar { display: flex; align-items: center; gap: 10px; padding: 10px 14px; border-bottom: 1px solid var(--border); font-size: 12.5px; }
  .scroller { overflow: auto; min-height: 40px; }
  .space { position: relative; }
  .row { all: unset; box-sizing: border-box; position: absolute; left: 0; right: 0; display: flex; align-items: center; gap: 8px; padding-right: 14px; cursor: pointer; font-size: 13px; }
  .row:hover, .row.selected { background: var(--surface-hover); }
  .row:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .waiting { color: var(--text-subtle); cursor: default; }
  .waiting:hover { background: none; }
  .sha { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; color: var(--text-muted); flex: none; }
  .summary { flex: 1; min-width: 60px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .summary.merge { color: var(--text-muted); }
  .meta { flex: none; color: var(--text-muted); font-size: 12px; white-space: nowrap; }
  .ref { flex: 0 1 auto; max-width: 180px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 1px 7px; border-radius: 999px; font-size: 11px; background: var(--neutral-bg); color: var(--neutral-fg); border: 1px solid var(--border); }
  .ref.head { background: var(--ok-bg); color: var(--ok-fg); border-color: transparent; font-weight: 600; }
  .ref.tag { background: var(--warn-bg); color: var(--warn-fg); border-color: transparent; }
  .ref.branch { background: var(--accent-soft); color: var(--accent); border-color: transparent; }
  .lines { position: absolute; left: 0; pointer-events: none; overflow: hidden; }
  .lines path { fill: none; stroke-width: 2; }
  .lines circle { stroke: var(--surface); stroke-width: 1.5; }
</style>
