<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { archiveApi, type Offer } from "#lib/archive";
  import type { HarnessKind } from "#lib/harness";
  import { newHistoryId, when, type SessionSummary } from "#lib/history";
  import { t } from "#lib/i18n/index.svelte";

  // Unterhaltungen, die im Terminal entstanden sind, als Kopie übernehmen.
  let {
    project,
    agent,
    onopen,
  }: { project: string; agent: (kind: HarnessKind) => string; onopen: (summary: SessionSummary) => void } = $props();

  let offers = $state<Offer[] | null>(null);
  let adopting = $state<string | null>(null);
  let adopted = $state<SessionSummary | null>(null);
  let error = $state<string | null>(null);

  const keyOf = (offer: Offer) => `${offer.harness}:${offer.id}`;

  $effect(() => {
    let current = true;
    archiveApi.offers(project).then(
      (list) => current && (offers = list),
      (err) => {
        if (!current) return;
        error = String(err);
        offers = [];
      },
    );
    return () => (current = false);
  });

  async function adopt(offer: Offer) {
    adopting = keyOf(offer);
    error = null;
    try {
      adopted = await archiveApi.adopt(project, offer, newHistoryId());
      offers = offers?.filter((o) => keyOf(o) !== keyOf(offer)) ?? null;
    } catch (err) {
      error = String(err);
    } finally {
      adopting = null;
    }
  }
</script>

<p class="ui-muted intro">{t("archive.terminalIntro")}</p>
{#if error}<p class="ui-badge ui-err" role="alert"><Pointed text={error} /></p>{/if}
{#if adopted}
  <div class="done" role="status">
    <span>{t("archive.adopted", { title: adopted.title || t("history.untitled") })}</span>
    <button class="ui-btn" onclick={() => onopen(adopted!)}>{t("common.open")}</button>
  </div>
{/if}
{#if offers === null}
  <p class="ui-muted">{t("archive.terminalLoading")}</p>
{:else if offers.length === 0}
  <p class="ui-muted">{t("archive.terminalEmpty")}</p>
{:else}
  <ul>
    {#each offers as offer (keyOf(offer))}
      <li>
        <div class="text">
          <span class="title">{offer.title || t("history.untitled")}</span>
          <span class="ui-muted meta">{when(offer.updated_at)} · {agent(offer.harness)}</span>
        </div>
        <button class="ui-btn" onclick={() => adopt(offer)} disabled={adopting !== null}>
          {t(adopting === keyOf(offer) ? "archive.adopting" : "archive.adopt")}
        </button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .intro { margin: 0 0 14px; max-width: 720px; line-height: 1.55; }
  .done { display: flex; align-items: center; justify-content: space-between; gap: 12px; background: var(--ok-bg); color: var(--ok-fg); border-radius: 8px; padding: 10px 14px; margin-bottom: 12px; }
  ul { list-style: none; margin: 0; padding: 0; background: var(--surface); border: 1px solid var(--border); border-radius: 12px; }
  li { display: flex; align-items: center; gap: 12px; padding: 11px 16px; border-top: 1px solid var(--border-subtle); }
  li:first-child { border-top: 0; }
  .text { flex: 1; min-width: 0; display: grid; gap: 2px; }
  .title { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { font-size: 12px; }
</style>
