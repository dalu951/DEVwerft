<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { dataChoice, dataOptions, dataValue, journeyApi, stateName, type DataOption, type Outlook, type Savepoint, type Trip } from "#lib/journey";

  // Zeigt vor dem Zurückgehen, was mit Schritten und Daten geschieht (ADR-0069).
  let {
    path,
    target,
    current,
    onGo,
    onClose,
  }: {
    path: string;
    target: Savepoint | null;
    /** Das Ziel ist der jetzige Stand: Es geht nur um die Daten. */
    current: boolean;
    onGo: (trip: Trip) => void;
    onClose: () => void;
  } = $props();

  let outlook = $state<Outlook | null>(null);
  let error = $state<string | null>(null);
  let data = $state("keep");
  let later = $state<"again" | "leave">("again");

  const options = $derived(outlook ? dataOptions(outlook) : []);
  const label = $derived(t(current ? "journey.travel.dataTitle" : "journey.saved.ask", { name: target ? stateName(target) : "" }));

  $effect(() => {
    const commit = target?.commit;
    outlook = null;
    error = null;
    later = "again";
    if (!commit) return;
    let stale = false;
    journeyApi.outlook(path, commit).then(
      (found) => {
        if (stale) return;
        outlook = found;
        data = dataValue(found.proposal);
      },
      (err) => {
        if (!stale) error = String(err);
      },
    );
    return () => {
      stale = true;
    };
  });

  function when(at: number): string {
    return new Date(at * 1000).toLocaleString(i18n.locale, { dateStyle: "short", timeStyle: "short" });
  }

  function text(option: DataOption): string {
    if (option.value === "keep" && option.offer) return t("journey.travel.keep");
    return option.offer ? t("journey.travel.copy", { when: when(option.offer.at) }) : t("journey.travel.empty");
  }

  function go() {
    if (target) onGo({ commit: target.commit, data: dataChoice(data), leave_out: later === "leave" });
  }
</script>

<Dialog open={target !== null} {label} {onClose}>
  <h2>{label}</h2>
  {#if error}
    <div class="notice error" role="alert"><Pointed text={error} /></div>
  {:else if !outlook}
    <p class="ui-muted" role="status">{t("journey.travel.looking")}</p>
  {:else}
    {#if !current}<p>{t("journey.saved.askText")}</p>{/if}
    {#if outlook.undone.length}
      <fieldset>
        <legend>{t("journey.travel.steps", { count: outlook.undone.length })}</legend>
        <ul>
          {#each outlook.undone as title, i (i)}<li>{title}</li>{/each}
        </ul>
        <label><input type="radio" bind:group={later} value="again" /> <span>{t("journey.travel.again")}</span></label>
        <label><input type="radio" bind:group={later} value="leave" /> <span>{t("journey.travel.leave")}</span></label>
      </fieldset>
    {/if}
    {#if options.length}
      <fieldset>
        <legend>{t("journey.travel.data")}</legend>
        {#if outlook.now && !outlook.keep_fits}<p class="ui-muted">{t("journey.travel.unfit")}</p>{/if}
        {#each options as option (option.value)}
          <label>
            <input type="radio" bind:group={data} value={option.value} />
            <span>
              {text(option)}
              {#if option.offer?.entries != null}<span class="ui-muted">{t("journey.travel.entries", { count: option.offer.entries })}</span>{/if}
              {#if option.offer?.own}<span class="ui-badge ui-neutral">{t("journey.travel.own")}</span>{/if}
            </span>
          </label>
        {/each}
        {#if outlook.now}<p class="ui-muted">{t("journey.travel.safe")}</p>{/if}
      </fieldset>
    {:else if current}
      <p>{t("journey.travel.noData")}</p>
    {/if}
  {/if}
  <div class="actions">
    {#if outlook && (!current || options.length)}
      <button class="ui-btn primary" onclick={go} disabled={current && data === "keep"}>{t(current ? "journey.travel.fetch" : "journey.saved.back")}</button>
    {/if}
    <button class="ui-btn" onclick={onClose}>{t("journey.cancel")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 15px; margin: 0; }
  p { line-height: 1.5; }
  fieldset { border: 1px solid var(--border); border-radius: 8px; margin: 0 0 14px; padding: 10px 14px 12px; min-width: 0; }
  legend { font-weight: 500; padding: 0 4px; }
  fieldset p { margin: 4px 0 8px; font-size: 13px; }
  fieldset label { display: flex; gap: 8px; align-items: baseline; padding: 4px 0; }
  ul { margin: 0 0 8px; padding-left: 20px; max-height: 140px; overflow-y: auto; }
  .actions { display: flex; gap: 8px; }
  .notice { margin: 10px 0; }
</style>
