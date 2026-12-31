<script lang="ts">
  // Welche Vorlieben für ein neues Produkt gelten (ADR-0146), jede einzeln
  // abschaltbar.
  import { t } from "#lib/i18n/index.svelte";
  import type { Liking } from "#lib/taste";

  let {
    likings,
    off = $bindable([]),
    disabled = false,
    onEdit,
  }: {
    likings: Liking[];
    /** Kennungen, die diesmal nicht gelten. */
    off?: string[];
    disabled?: boolean;
    onEdit: () => void;
  } = $props();

  const toggle = (id: string) => (off = off.includes(id) ? off.filter((o) => o !== id) : [...off, id]);
</script>

<fieldset {disabled}>
  <legend>{t("taste.title")}</legend>
  <p class="ui-muted">{t("taste.hint")}</p>
  {#each likings as liking (liking.id)}
    <label><input type="checkbox" checked={!off.includes(liking.id)} onchange={() => toggle(liking.id)} /> {liking.text}</label>
  {/each}
  <button type="button" class="ui-btn" onclick={onEdit}>{t("taste.edit")}</button>
</fieldset>

<style>
  fieldset { border: 0; padding: 0; margin: 0; display: grid; gap: 8px; }
  legend { font-weight: 600; font-size: 15px; padding: 0; margin-bottom: 4px; }
  p { margin: 0; font-size: 13px; }
  label { display: flex; align-items: center; gap: 10px; }
  button { justify-self: start; margin-top: 4px; }
</style>
