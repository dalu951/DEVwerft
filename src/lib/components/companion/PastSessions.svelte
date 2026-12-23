<script lang="ts">
  import { companion } from "#lib/companion";
  import { statusLabel, when } from "#lib/history";
  import { t } from "#lib/i18n/index.svelte";
  import type { Past } from "#lib/talk.svelte";

  // Frühere Unterhaltungen eines Projekts am Handy (ADR-0078).
  let { project, onOpen }: { project: string; onOpen: (id: string) => void } = $props();

  const list = $derived(companion.ask<Past[]>({ what: "history", project }));
</script>

{#await list}
  <p class="muted small">{t("common.loading")}</p>
{:then items}
  <ul>
    {#each items as item (item.id)}
      <li>
        <button onclick={() => onOpen(item.id)}>
          <span class="title">{item.title || t("history.untitled")}</span>
          <span class="muted small">
            {[when(item.updated_at), item.agent, item.status === "done" ? null : statusLabel[item.status]].filter(Boolean).join(" · ")}
          </span>
        </button>
      </li>
    {:else}
      <li class="muted small">{t("mobile.noHistory")}</li>
    {/each}
  </ul>
{:catch err}
  <p class="notice error" role="alert">{String(err).replace(/^Error: /, "")}</p>
{/await}

<style>
  .small { font-size: 12.5px; }
  ul { list-style: none; margin: 0; padding: 0; border-top: 1px solid var(--border-subtle); }
  li + li { border-top: 1px solid var(--border-subtle); }
  button { all: unset; box-sizing: border-box; width: 100%; display: grid; gap: 2px; padding: 11px 0; cursor: pointer; }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 6px; }
  .title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  li:not(:has(button)) { padding: 11px 0; }
</style>
