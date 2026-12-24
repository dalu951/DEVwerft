<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { MAX_MINUTES, MIN_MINUTES, checkLimitApi, readMinutes } from "#lib/checkLimit";
  import { t } from "#lib/i18n/index.svelte";

  let text = $state("");
  let saved = $state<number | null>(null);
  let error = $state<string | null>(null);

  checkLimitApi
    .get()
    .then((limit) => {
      saved = limit.minutes;
      text = String(limit.minutes);
    })
    .catch((err) => (error = String(err)));

  async function save() {
    const minutes = readMinutes(text);
    if (minutes === null) {
      error = t("checkLimit.range", { min: MIN_MINUTES, max: MAX_MINUTES });
      return;
    }
    error = null;
    if (minutes === saved) return;
    try {
      await checkLimitApi.save(minutes);
      saved = minutes;
    } catch (err) {
      error = String(err);
    }
  }
</script>

<section class="ui-card">
  <div class="row">
    <label for="check-limit">
      <strong>{t("checkLimit.title")}</strong>
      <span class="ui-muted small block" id="check-limit-hint">{t("checkLimit.hint")}</span>
    </label>
    <span class="value">
      <input
        id="check-limit"
        class="ui-input"
        inputmode="numeric"
        aria-describedby="check-limit-hint"
        aria-invalid={error !== null}
        disabled={saved === null}
        bind:value={text}
        onchange={save}
      />
      {t("checkLimit.minutes")}
    </span>
  </div>
  {#if error}<p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>{/if}
</section>

<style>
  section { margin-top: 16px; padding: 14px 16px; }
  .row { display: flex; justify-content: space-between; align-items: center; gap: 16px; }
  .value { display: flex; align-items: center; gap: 8px; white-space: nowrap; }
  input { width: 72px; text-align: right; }
  .small { font-size: 12px; }
  .block { display: block; margin-top: 2px; line-height: 1.5; }
  p { margin: 8px 0 0; }
</style>
