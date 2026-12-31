<script lang="ts">
  // Was mitgebracht wurde, was beim fremden Dienst bleibt und was fehlt (ADR-0127).
  import { t } from "#lib/i18n/index.svelte";
  import { foundTitle, type Found } from "#lib/takeover";

  let { found }: { found: Found } = $props();

  const live = $derived(found.kept.length > 0 || found.ties.some((tie) => ["supabase", "firebase", "base44", "database"].includes(tie)));
  const uid = $props.id();
</script>

<section class="ui-card" aria-labelledby={uid}>
  <h2 id={uid}>{foundTitle(found)}</h2>
  {#if !found.starts}<p class="notice info">{t("takeover.noStart")}</p>{/if}
  {#if found.missing.length}
    <h3>{t("takeover.missing")}</h3>
    <ul>
      {#each found.missing as name (name)}<li><code>{name}</code></li>{/each}
    </ul>
    <p class="ui-muted">{t("takeover.missingHint")}</p>
  {/if}
  {#if found.ties.length}
    <h3>{t("takeover.stays")}</h3>
    <ul>
      {#each found.ties as tie (tie)}<li>{t(`takeover.tie.${tie}`)}</li>{/each}
    </ul>
  {:else}
    <p>{t("takeover.staysNothing")}</p>
  {/if}
  {#if live}<p class="ui-muted">{t("takeover.live")}</p>{/if}
  {#if found.kept.length}<p class="ui-muted">{t("takeover.kept", { files: found.kept.join(", ") })}</p>{/if}
</section>

<style>
  h2 { font-size: 16px; margin: 0 0 6px; }
  h3 { font-size: 14px; margin: 14px 0 6px; }
  ul { margin: 0; padding-left: 20px; display: grid; gap: 4px; line-height: 1.5; }
  p { margin: 8px 0 0; line-height: 1.5; }
  code { overflow-wrap: anywhere; }
</style>
