<script lang="ts">
  // Was sich im Code angesammelt hat, wie es sich entwickelt und ein kleiner
  // Aufräumschritt im Monat (ADR-0161).
  import { onDestroy } from "svelte";
  import CommandNote from "#lib/components/CommandNote.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import type { HarnessInfo, HarnessKind } from "#lib/harness";
  import { formatNumber, t } from "#lib/i18n/index.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import { invoke } from "#lib/tauri";
  import { usable } from "#lib/upgrade.svelte";
  import { amount, ballast, dayText, endingText, healthApi, KINDS, linesText, placeText, trendText, type HealthView } from "#lib/health";

  let { repo }: { repo: string } = $props();

  let view = $state<HealthView | null>(null);
  let agents = $state<HarnessInfo[] | null>(null);
  let harness = $state<HarnessKind | null>(null);
  let busy = $state(false);
  let stopping = $state(false);
  let error = $state<string | null>(null);

  const sum = $derived(view?.health?.sum ?? null);
  const trend = $derived(view && trendText(view));
  const groups = $derived(
    KINDS.map((kind) => ({ kind, lines: sum ? amount(sum, kind) : 0, finds: view?.health?.finds.filter((f) => f.kind === kind) ?? [] })).filter(
      (g) => g.finds.length,
    ),
  );
  const early = $derived(!!view && view.open_from * 1000 > Date.now());
  const rows = $derived(view && sum ? [...view.past, { ...sum, at: 0 }] : []);

  async function load() {
    try {
      view = await healthApi.view(repo);
      if (!view.running) stopping = false;
    } catch (err) {
      error = String(err);
    }
  }

  async function start() {
    if (!harness) return;
    busy = true;
    error = null;
    try {
      await healthApi.tidy(repo, harness);
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      void load();
    }
  }

  function stop() {
    stopping = true;
    healthApi.stop(repo).catch((err) => (error = String(err)));
  }

  invoke<HarnessInfo[]>("harnesses")
    .then((all) => {
      agents = usable(all);
      harness = agents[0]?.kind ?? null;
    })
    .catch((err) => (error = String(err)));

  void load();
  // Der Projektwechsel baut die Ansicht neu auf, siehe CareView.
  // svelte-ignore state_referenced_locally
  const listening = healthApi.onChanged(repo, load);
  onDestroy(() => void listening.then((off) => off()).catch(() => {}));

  $effect(() => {
    inbox.show({ place: "health", project: repo, record: null });
    return () => inbox.show(null);
  });
</script>

<h2>{t("health.title")}</h2>
<p class="muted">{t("health.intro")}</p>
{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}

{#if !view}
  {#if !error}<p role="status">{t("health.measuring")}</p>{/if}
{:else}
  {#if !sum?.files}
    <section class="card">{t("health.none")}</section>
  {:else}
    <section class="card">
      <strong>{t("health.size", { count: sum.files, lines: formatNumber(sum.lines) })}</strong>
      {#if !groups.length}<p>{t("health.clean")}</p>{/if}
      {#each groups as g (g.kind)}
        <details>
          <summary>{t(`health.kind.${g.kind}`)}: {linesText(g.lines)}</summary>
          <p class="muted">{t(`health.about.${g.kind}`)}</p>
          <ul>
            {#each g.finds as find, i (i)}
              <li>
                {#if g.kind === "unused"}<strong>{find.name ?? t("health.wholeFile")}</strong>{/if}
                {#each find.places as place, n (n)}<span class="mono">{placeText(find, place)}</span>{/each}
                <span class="muted">{linesText(find.lines)}</span>
              </li>
            {/each}
          </ul>
          {#if g.finds.length >= 60}<p class="muted">{t("health.more")}</p>{/if}
        </details>
      {/each}
    </section>

    <section class="card">
      <h3 id="health-history">{t("health.history")}</h3>
      {#if trend}
        <p>{trend}</p>
        <table aria-labelledby="health-history">
          <thead>
            <tr>
              <th scope="col">{t("health.col.date")}</th>
              <th scope="col">{t("health.col.lines")}</th>
              <th scope="col">{t("health.kind.unused")}</th>
              <th scope="col">{t("health.kind.double")}</th>
              <th scope="col">{t("health.col.long")}</th>
            </tr>
          </thead>
          <tbody>
            {#each rows as row (row.at)}
              <tr>
                <th scope="row">{row.at ? dayText(row.at) : t("health.today")}</th>
                <td>{formatNumber(row.lines)}</td>
                {#each KINDS as kind (kind)}<td>{formatNumber(amount(row, kind))}</td>{/each}
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <p class="muted">{t("health.historyNone")}</p>
      {/if}
    </section>

    <section class="card">
      <h3>{t("health.tidy")}</h3>
      <p>{t("health.tidyText")}</p>
      <p class="muted">{t(view.auto ? "health.auto" : "health.autoOff")}</p>
      {#if view.running}
        <div class="now">
          <strong role="status">{view.stage ? t(`health.stage.${view.stage}`) : t("health.starting")}</strong>
          <button class="secondary" onclick={stop} disabled={stopping}>{t(stopping ? "health.stopping" : "health.stop")}</button>
        </div>
      {:else if early}
        <p>{t("health.nextFrom", { date: dayText(view.open_from) })}</p>
      {:else if !ballast(sum)}
        <p>{t("health.nothing")}</p>
      {:else if agents && !agents.length}
        <div class="notice warn">{t("health.noAgent")}</div>
      {:else if agents}
        <div class="now">
          <label>
            {t("health.agent")}
            <select class="ui-input" bind:value={harness} disabled={busy}>
              {#each agents as h (h.kind)}<option value={h.kind}>{h.label}</option>{/each}
            </select>
          </label>
          <button class="primary" onclick={start} disabled={busy || !harness}>{t("health.start")}</button>
        </div>
        <CommandNote {harness} project={repo} autonomy="autonomous" />
      {/if}
    </section>
  {/if}

  {#if view.tidies.some((tidy) => tidy.ending)}
    <section class="card">
      <h3>{t("health.last")}</h3>
      <ul class="past">
        {#each view.tidies.filter((tidy) => tidy.ending) as tidy (tidy.id)}
          <li>
            <strong>{dayText(tidy.started)}, {t(`health.kind.${tidy.kind}`)}</strong>
            {#each new Set(tidy.places.map((place) => place.path)) as path (path)}<span class="mono">{path}</span>{/each}
            <span class="block"><Pointed text={endingText(tidy)} /></span>
            {#if tidy.ending?.kind === "proposed"}
              <a href={tidy.ending.url} target="_blank" rel="noreferrer">{t("health.open")}</a>
            {/if}
            {#if tidy.after}
              <span class="muted block">{t("health.change", { before: formatNumber(tidy.before.lines), after: formatNumber(tidy.after.lines) })}</span>
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/if}

<style>
  section { margin-bottom: 16px; font-size: 13px; }
  section p { margin: 6px 0; }
  h3 { margin: 0 0 6px; font-size: 14px; }
  details { margin-top: 10px; }
  summary { cursor: pointer; }
  ul { margin: 0; padding-left: 20px; display: grid; gap: 6px; max-height: 320px; overflow: auto; }
  .past { max-height: none; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; overflow-wrap: anywhere; margin-right: 8px; }
  .block { display: block; }
  a { color: inherit; }
  .now { display: flex; flex-wrap: wrap; align-items: end; gap: 12px; margin: 10px 0; }
  .now label { display: grid; gap: 4px; }
  table { border-collapse: collapse; width: 100%; }
  th, td { padding: 6px 8px; text-align: right; border-bottom: 1px solid var(--border); font-variant-numeric: tabular-nums; }
  th { font-weight: 500; }
  th:first-child { text-align: left; }
</style>
