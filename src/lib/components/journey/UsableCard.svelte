<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { HUMAN_CHECKS, barrierGroups, placeText, usableSummary, type Usability } from "#lib/usable";

  let {
    usability,
    ready,
  }: {
    usability: Usability | null;
    /** Das Produkt ruht. Vorher wird vielleicht gerade noch nachgebessert. */
    ready: boolean;
  } = $props();

  const groups = $derived(usability ? barrierGroups(usability) : []);
</script>

<section class="ui-card" aria-labelledby="usable-title">
  <h2 id="usable-title">{t("usable.title")}</h2>
  <p>{usability ? usableSummary(usability) : t("usable.never")}</p>
  {#if groups.length && ready}<p>{t("usable.left")}</p>{/if}

  {#if usability}
    {#if groups.length}
      <ul class="kinds">
        {#each groups as { kind, places } (kind)}
          <li>
            <details>
              <summary>
                <span class="mark" aria-hidden="true">!</span>
                <span class="grow">{t(`usable.kind.${kind}`)}</span>
                <span class="ui-muted small">{t("usable.count", { count: places.length })}</span>
              </summary>
              <div class="inner">
                <p>{t(`usable.why.${kind}`)}</p>
                <ul class="plain">
                  {#each places as place, i (i)}<li>{placeText(place)}</li>{/each}
                </ul>
              </div>
            </details>
          </li>
        {/each}
      </ul>
    {/if}
    <details class="human">
      <summary><span class="grow">{t("usable.human.title")}</span></summary>
      <p>{t("usable.human.intro")}</p>
      <ul class="plain">
        {#if usability.unsure.length}<li>{t("usable.human.unsure", { count: usability.unsure.length })}</li>{/if}
        {#each HUMAN_CHECKS as check (check)}<li>{t(`usable.human.${check}`)}</li>{/each}
      </ul>
    </details>
  {/if}
</section>

<style>
  h2 { font-size: 15px; margin: 0; }
  p { margin: 8px 0 0; line-height: 1.5; }
  .small { font-size: 12px; }
  .kinds { list-style: none; margin: 12px 0 0; padding: 0; }
  .kinds > li { border-top: 1px solid var(--border); }
  .human { margin-top: 12px; border-top: 1px solid var(--border); }
  .kinds + .human { margin-top: 0; }
  summary { display: flex; gap: 12px; align-items: center; padding: 9px 0; cursor: pointer; list-style: none; }
  summary::-webkit-details-marker { display: none; }
  summary::after { content: "›"; color: var(--text-subtle); transition: transform 0.15s; }
  details[open] > summary::after { transform: rotate(90deg); }
  .grow { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .mark { width: 16px; text-align: center; color: var(--warn-fg); font-weight: 700; }
  .inner { padding: 0 0 14px 28px; }
  .inner p, .human p { margin-top: 0; }
  .plain { margin: 6px 0 0; padding-left: 20px; line-height: 1.7; font-size: 13px; overflow-wrap: anywhere; }
</style>
