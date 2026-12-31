<script lang="ts">
  // Bisheriger Aufwand neben der Schätzung, am Ende der tatsächliche.
  import LimitField from "#lib/components/journey/LimitField.svelte";
  import { duration } from "#lib/duration";
  import { costSpan, exceeded, limitText, money, outlookText, paid, shares, timeSpan, type Effort, type Limit } from "#lib/effort";
  import { t } from "#lib/i18n/index.svelte";
  import { quotaText } from "#lib/quota.svelte";

  let {
    effort,
    busy,
    halted = false,
    onLimit,
  }: {
    effort: Effort;
    busy: boolean;
    /** Hält der Bau an der Grenze, steht das Feld zum Erhöhen schon darüber. */
    halted?: boolean;
    /** Fehlt am Handy. */
    onLimit?: (limit: Limit | null) => Promise<boolean>;
  } = $props();

  let changing = $state(false);
  let limit = $state<Limit | null | undefined>();

  const forecast = $derived(effort.forecast);
  const priced = $derived(paid(forecast) && (effort.spent.cents !== null || !!forecast?.cents));
  const late = $derived(effort.done ? null : exceeded(effort));
  const ahead = $derived(effort.done ? null : outlookText(effort));
  const parts = $derived(shares(effort.parts ?? []));
  const left = $derived(!effort.done && forecast?.billing === "plan" ? quotaText(effort.quota) : null);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (limit !== undefined && (await onLimit?.(limit))) changing = false;
  }
</script>

<div class="ui-card effort">
  <h2>{t("effort.title")}</h2>
  <table>
    <thead>
      <tr>
        <td></td>
        <th scope="col">{t(effort.done ? "effort.actual" : "effort.so")}</th>
        {#if forecast}<th scope="col">{t("effort.expected")}</th>{/if}
      </tr>
    </thead>
    <tbody>
      <tr>
        <th scope="row">{t("effort.time")}</th>
        <td>{duration(effort.spent.seconds / 60)}</td>
        {#if forecast}<td>{timeSpan(forecast)}</td>{/if}
      </tr>
      {#if priced}
        <tr>
          <th scope="row">{t("effort.cost")}</th>
          <td>{effort.spent.cents === null ? t("effort.none") : money(effort.spent.cents)}</td>
          {#if forecast}<td>{costSpan(forecast) ?? "–"}</td>{/if}
        </tr>
      {/if}
    </tbody>
  </table>
  {#if effort.done}<p class="ui-muted">{t("effort.done")}{#if effort.wishes} {t("effort.wishes", { count: effort.wishes })}{/if}</p>{/if}
  {#if ahead}<p>{ahead}</p>{/if}
  {#if late}<p>{late}</p>{/if}
  {#if left}<p class="ui-muted">{left}</p>{/if}
  {#if parts.length}
    <details>
      <summary>{t("effort.parts")}</summary>
      <table>
        <thead>
          <tr><th scope="col">{t("effort.part")}</th><th scope="col">{t("effort.model")}</th><th scope="col">{t("effort.share")}</th></tr>
        </thead>
        <tbody>
          {#each parts as part (`${part.phase} ${part.model}`)}
            <tr>
              <th scope="row">{t(`effort.phase.${part.phase}`)}</th>
              <td>{part.model ?? t("effort.usual")}</td>
              <td>{part.percent < 1 ? "<1" : part.percent} %</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </details>
  {/if}
  {#if !effort.done && forecast && !halted}
    {#if changing}
      <form onsubmit={save}>
        <LimitField suggested={effort.limit ?? forecast.limit} on {busy} bind:limit />
        <button class="ui-btn primary" disabled={busy || limit === undefined}>{t("effort.save")}</button>
        <button type="button" class="ui-btn" onclick={() => (changing = false)}>{t("journey.cancel")}</button>
      </form>
    {:else}
      <p class="row">
        <span class="ui-muted">{effort.limit ? t("effort.limitAt", { limit: limitText(effort.limit) }) : t("effort.noLimit")}</span>
        {#if onLimit}<button class="ui-btn" onclick={() => (changing = true)} disabled={busy}>{t(effort.limit ? "effort.change" : "effort.set")}</button>{/if}
      </p>
    {/if}
  {/if}
</div>

<style>
  .effort { display: flex; flex-direction: column; gap: 10px; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 0; font-size: 13px; line-height: 1.5; }
  table { border-collapse: collapse; width: fit-content; }
  th, td { text-align: left; padding: 4px 28px 4px 0; font-weight: 400; background: none; border: 0; }
  thead th, tbody th { color: var(--text-muted); font-size: 13px; }
  tbody td:nth-child(2) { font-weight: 600; }
  details table { margin-top: 8px; }
  details tbody td:nth-child(2) { font-weight: 400; }
  details td:last-child { font-variant-numeric: tabular-nums; }
  summary { cursor: pointer; font-size: 13px; }
  .row, form { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; }
</style>
