<script lang="ts">
  import { onMount } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { awakeApi, awakeNote, type AwakeStatus } from "#lib/awake";
  import { t } from "#lib/i18n/index.svelte";

  let status = $state<AwakeStatus | null>(null);
  let error = $state<string | null>(null);
  const note = $derived(awakeNote(status));

  async function load() {
    try {
      status = await awakeApi.status();
    } catch (err) {
      error = String(err);
    }
  }

  onMount(() => {
    void load();
    const listening = awakeApi.onChanged(() => void load());
    return () => void listening.then((stop) => stop()).catch(() => {});
  });

  async function save(enabled: boolean) {
    error = null;
    try {
      await awakeApi.save(enabled);
    } catch (err) {
      error = String(err);
    }
    await load();
  }
</script>

<section class="ui-card">
  <label>
    <input
      type="checkbox"
      aria-describedby="awake-hint"
      disabled={status === null}
      checked={status?.enabled ?? true}
      onchange={(event) => save(event.currentTarget.checked)}
    />
    <span>
      <strong>{t("awake.title")}</strong>
      <span class="ui-muted small" id="awake-hint">{t("awake.hint")}</span>
    </span>
  </label>
  {#if note}<p class="ui-badge {note.tone}" role="status">{t(note.key)}</p>{/if}
  {#if error}<p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>{/if}
</section>

<style>
  section { margin-top: 16px; padding: 14px 16px; }
  label { display: flex; align-items: flex-start; gap: 10px; cursor: pointer; }
  .small { display: block; margin-top: 2px; font-size: 12px; line-height: 1.5; }
  p { margin: 8px 0 0 24px; }
</style>
