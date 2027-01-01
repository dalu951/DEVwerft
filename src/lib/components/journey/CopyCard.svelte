<script lang="ts">
  import Dictate from "#lib/components/Dictate.svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { journeyApi } from "#lib/journey";
  import { nameProblem } from "#lib/project";
  import { workspace } from "#lib/projects.svelte";

  // Aus einem fertigen Produkt ein zweites machen (ADR-0145).
  let { path, name }: { path: string; name: string } = $props();

  let open = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let copy = $state("");
  let wish = $state("");
  const problem = $derived(nameProblem(copy));

  function start() {
    copy = t("journey.copy.suggestion", { name });
    wish = "";
    error = null;
    open = true;
  }

  async function make(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      await journeyApi.copy(path, copy, wish);
      open = false;
      // Die Kopie ist jetzt gewählt, die Ansicht baut sich mit ihr neu auf.
      await workspace.load();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="ui-card copy">
  <div>
    <h2>{t("journey.copy.title")}</h2>
    <p class="ui-muted">{t("journey.copy.text")}</p>
  </div>
  <button class="ui-btn" onclick={start}>{t("journey.copy.open")}</button>
</div>

<Dialog {open} label={t("journey.copy.ask", { name })} onClose={() => busy || (open = false)}>
  <h2>{t("journey.copy.ask", { name })}</h2>
  <form onsubmit={make}>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    <label>
      <span>{t("journey.copy.name")}</span>
      <input class="ui-input" type="text" bind:value={copy} disabled={busy} />
    </label>
    {#if problem}<p class="problem" role="alert"><Pointed text={problem} /></p>{/if}
    <Dictate bind:value={wish} disabled={busy}>
      <label>
        <span>{t("journey.copy.wish")}</span>
        <textarea rows="3" bind:value={wish} placeholder={t("journey.copy.placeholder")} disabled={busy}></textarea>
      </label>
    </Dictate>
    <p class="ui-muted">{t("journey.copy.stays")}</p>
    <div class="actions">
      <button class="ui-btn primary" disabled={busy || !copy.trim() || !!problem}>{t(busy ? "journey.copy.busy" : "journey.copy.go")}</button>
      <button type="button" class="ui-btn" onclick={() => (open = false)} disabled={busy}>{t("journey.cancel")}</button>
    </div>
  </form>
</Dialog>

<style>
  .copy { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
  .copy .ui-btn { flex-shrink: 0; }
  h2 { font-size: 15px; margin: 0; }
  p { margin: 4px 0 0; line-height: 1.5; font-size: 13px; }
  form { display: flex; flex-direction: column; gap: 12px; margin-top: 14px; }
  label { display: flex; flex-direction: column; gap: 6px; }
  label span { font-weight: 500; }
  .problem { color: var(--err-fg); margin: 0; }
  .actions { display: flex; gap: 8px; }
  .notice { margin: 0; }
</style>
