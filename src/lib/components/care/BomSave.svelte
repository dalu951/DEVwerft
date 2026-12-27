<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Stückliste eines gesicherten Stands speichern (ADR-0092).
  import { save } from "@tauri-apps/plugin-dialog";
  import { bomFile, security, uncheckedText, type SavedBom } from "#lib/care";
  import { t } from "#lib/i18n/index.svelte";

  let { path, commit = null }: { path: string; commit?: string | null } = $props();

  let saved = $state<SavedBom | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function store() {
    error = null;
    saved = null;
    busy = true;
    try {
      const target = await save({
        title: t("bom.save"),
        defaultPath: bomFile(path),
        filters: [{ name: t("bom.kind"), extensions: ["json"] }],
      });
      if (target) saved = await security.saveBom(path, commit, target);
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="bom">
  <p class="ui-muted">{t(commit ? "bom.textOnline" : "bom.text")}</p>
  <button class="ui-btn" onclick={store} disabled={busy}>{t("bom.save")}</button>
  {#if error}<p class="error" role="alert"><Pointed text={error} /></p>{/if}
  {#if saved}
    <div role="status">
      <p>{t("bom.saved", { count: saved.packages })}</p>
      {#if saved.unchecked.length}
        <p>{t("bom.missing")}</p>
        <ul>
          {#each saved.unchecked as open (open.file + open.reason)}
            <li><code>{open.file}</code>: {uncheckedText(open)}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>

<style>
  .bom { display: grid; gap: 10px; justify-items: start; }
  p { margin: 0; line-height: 1.55; max-width: 640px; }
  ul { margin: 6px 0 0; padding-left: 20px; overflow-wrap: anywhere; }
  .error { color: var(--err-fg); }
</style>
