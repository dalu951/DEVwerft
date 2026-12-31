<script lang="ts">
  // Neues Passwort für die Sicherung (ADR-0132). Der Hinweis steht immer davor:
  // Ein vergessenes Passwort kann niemand ersetzen.
  import type { Snippet } from "svelte";
  import { MIN_PASSWORD, passwordProblem } from "#lib/backup";
  import { t } from "#lib/i18n/index.svelte";

  let {
    busy,
    label,
    onSubmit,
    children,
  }: {
    busy: boolean;
    label: string;
    onSubmit: (password: string) => void;
    /** Weitere Schaltflächen neben der zum Absenden. */
    children?: Snippet;
  } = $props();

  let password = $state("");
  let again = $state("");
  let understood = $state(false);
  const uid = $props.id();
  const problem = $derived(passwordProblem(password, again, understood));

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!problem && !busy) onSubmit(password);
  }
</script>

<form onsubmit={submit}>
  <p class="warning" id="{uid}-warning">{t("backup.lock.warning")}</p>
  <label class="field">
    {t("backup.lock.password")}
    <input class="ui-input" type="password" autocomplete="new-password" bind:value={password} disabled={busy} aria-describedby="{uid}-warning {uid}-problem" />
  </label>
  <label class="field">
    {t("backup.lock.again")}
    <input class="ui-input" type="password" autocomplete="new-password" bind:value={again} disabled={busy} aria-describedby="{uid}-problem" />
  </label>
  <p class="ui-muted problem" id="{uid}-problem" role="status">
    {#if problem === "short"}{t("backup.lock.short", { count: MIN_PASSWORD })}{:else if problem === "different" && again}{t("backup.lock.different")}{/if}
  </p>
  <label class="check"><input type="checkbox" bind:checked={understood} disabled={busy} /> {t("backup.lock.understood")}</label>
  <div class="buttons">
    {@render children?.()}
    <button class="ui-btn primary" disabled={busy || !!problem}>{busy ? t("backup.lock.working") : label}</button>
  </div>
</form>

<style>
  form { display: grid; gap: 12px; }
  .warning { margin: 0; padding: 10px 12px; border-radius: 8px; background: var(--warn-bg); color: var(--warn-fg); line-height: 1.5; }
  .field { display: flex; flex-direction: column; gap: 4px; font-weight: 500; }
  .problem { margin: 0; font-size: 12px; min-height: 1.4em; }
  .check { display: flex; gap: 8px; align-items: center; cursor: pointer; }
  .buttons { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 10px; }
</style>
