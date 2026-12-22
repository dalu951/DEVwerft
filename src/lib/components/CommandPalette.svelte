<script lang="ts">
  import { isPaletteShortcut, loadRecent, remember, saveRecent, search, type Command } from "$lib/commands";
  import { t } from "$lib/i18n/index.svelte";

  let { commands }: { commands: () => Command[] } = $props();

  let open = $state(false);
  let query = $state("");
  let selected = $state(0);
  let recent = $state(loadRecent());
  let input = $state<HTMLInputElement | null>(null);
  let list = $state<HTMLElement | null>(null);

  const results = $derived(open ? search(commands(), query, recent) : []);

  export function show() {
    query = "";
    selected = 0;
    open = true;
  }

  function close() {
    open = false;
  }

  function run(command: Command) {
    recent = remember(recent, command.id);
    saveRecent(recent);
    close();
    command.run();
  }

  function onWindowKey(event: KeyboardEvent) {
    if (isPaletteShortcut(event)) {
      event.preventDefault();
      if (open) close();
      else show();
    }
  }

  function onKey(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!results.length) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      selected = (selected + step + results.length) % results.length;
    } else if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      const command = results[selected];
      if (command) run(command);
    }
  }

  // Neue Suche beginnt oben.
  $effect(() => {
    void query;
    selected = 0;
  });

  $effect(() => {
    if (open) input?.focus();
  });

  // Gewählten Eintrag sichtbar halten.
  $effect(() => {
    list?.querySelector(`[data-index="${selected}"]`)?.scrollIntoView({ block: "nearest" });
  });
</script>

<svelte:window onkeydown={onWindowKey} />

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}></div>
  <div class="palette" role="dialog" aria-modal="true" aria-label={t("palette.label")}>
    <input
      bind:this={input}
      bind:value={query}
      onkeydown={onKey}
      placeholder={t("palette.placeholder")}
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-activedescendant={results.length ? `palette-item-${selected}` : undefined}
      autocomplete="off"
      spellcheck="false"
    />
    <ul id="palette-list" role="listbox" bind:this={list}>
      {#each results as command, i (command.id)}
        <li
          id="palette-item-{i}"
          data-index={i}
          role="option"
          aria-selected={i === selected}
          class:selected={i === selected}
          onmousemove={() => (selected = i)}
          onclick={() => run(command)}
          onkeydown={() => {}}
        >
          <span class="title">{command.title}</span>
          {#if command.hint}<span class="hint">{command.hint}</span>{/if}
          <span class="group">{command.group}</span>
        </li>
      {:else}
        <li class="empty" role="presentation">{t("palette.empty")}</li>
      {/each}
    </ul>
    <div class="footer">{t("palette.footer")}</div>
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(9, 9, 11, 0.35); z-index: 100; }
  .palette {
    position: fixed; top: 12vh; left: 50%; transform: translateX(-50%); z-index: 101;
    width: min(620px, calc(100vw - 32px)); background: #fff; border: 1px solid #e4e4e7; border-radius: 14px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.18); overflow: hidden; display: flex; flex-direction: column;
  }
  input {
    font: inherit; font-size: 16px; border: none; outline: none; padding: 16px 18px; background: transparent;
    color: inherit; border-bottom: 1px solid #f4f4f5;
  }
  ul { list-style: none; margin: 0; padding: 6px; max-height: 50vh; overflow-y: auto; }
  li { display: flex; align-items: center; gap: 10px; padding: 9px 12px; border-radius: 8px; cursor: pointer; }
  li.selected { background: #f4f4f5; }
  .title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hint { color: #a1a1aa; font-size: 12px; max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .group { color: #71717a; font-size: 12px; white-space: nowrap; }
  .empty { color: #71717a; cursor: default; }
  .footer { font-size: 12px; color: #a1a1aa; padding: 8px 14px; border-top: 1px solid #f4f4f5; }
  @media (prefers-color-scheme: dark) {
    .palette { background: #18181b; border-color: #27272a; }
    input, .footer { border-color: #27272a; }
    li.selected { background: #27272a; }
  }
  :global(:root[data-theme="dark"]) .palette { background: #18181b; border-color: #27272a; color: #fafafa; }
  :global(:root[data-theme="dark"]) input, :global(:root[data-theme="dark"]) .footer { border-color: #27272a; }
  :global(:root[data-theme="dark"]) li.selected { background: #27272a; }
  :global(:root[data-theme="light"]) .palette { background: #fff; border-color: #e4e4e7; color: #18181b; }
  :global(:root[data-theme="light"]) input, :global(:root[data-theme="light"]) .footer { border-color: #f4f4f5; }
  :global(:root[data-theme="light"]) li.selected { background: #f4f4f5; }
</style>
