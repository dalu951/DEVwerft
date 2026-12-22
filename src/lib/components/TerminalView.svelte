<script lang="ts">
  import XTerm from "$lib/components/terminal/XTerm.svelte";
  import { t } from "$lib/i18n/index.svelte";
  import {
    groupScripts,
    selectedTab,
    sourceLabel,
    statusText,
    terminalApi,
    type Script,
    type TerminalEvent,
    type TerminalInfo,
  } from "$lib/terminal";

  // Der Ordner kommt aus dem gewählten Projekt (ADR-0016). Terminals laufen
  // im Backend weiter, wenn man die Ansicht verlässt (ADR-0020).
  let { repo }: { repo: string } = $props();

  let scripts = $state<Script[]>([]);
  let terminals = $state<TerminalInfo[]>([]);
  let selected = $state<number | null>(null);
  let error = $state<string | null>(null);
  let loadingScripts = $state(true);
  let showPreview = $state(true);
  let reloadKey = $state(0);

  const groups = $derived(groupScripts(scripts));
  const current = $derived(terminals.find((item) => item.id === selected) ?? null);
  const preview = $derived(current?.url && current.running ? current.url : null);

  async function loadScripts() {
    loadingScripts = true;
    try {
      scripts = await terminalApi.scripts(repo);
    } catch (err) {
      error = String(err);
    } finally {
      loadingScripts = false;
    }
  }

  async function loadTerminals() {
    try {
      terminals = await terminalApi.list(repo);
      if (selected !== null && !terminals.some((item) => item.id === selected)) select(terminals.at(-1)?.id ?? null);
      if (selected === null && terminals.length) select(terminals[0].id);
    } catch {
      // Ohne Backend (z. B. im Browser) bleibt die Liste leer.
    }
  }

  function select(id: number | null) {
    selected = id;
    selectedTab[repo] = id ?? undefined;
  }

  $effect(() => {
    selected = selectedTab[repo] ?? null;
    loadScripts();
    loadTerminals();
    const timer = setInterval(loadTerminals, 2_000);
    return () => clearInterval(timer);
  });

  function runningFor(script: Script) {
    return terminals.find((item) => item.script === script.id && item.running) ?? null;
  }

  async function open(script: Script | null) {
    error = null;
    try {
      if (script) {
        const running = runningFor(script);
        if (running) return select(running.id);
        // Eine beendete Aufgabe ersetzt ihr altes Terminal.
        for (const old of terminals.filter((item) => item.script === script.id)) await terminalApi.close(old.id);
      }
      const info = await terminalApi.open(repo, script?.id ?? null, 100, 30, () => {});
      terminals = [...(script ? terminals.filter((item) => item.script !== script.id) : terminals), info];
      select(info.id);
      if (script?.dev_server) showPreview = true;
    } catch (err) {
      error = String(err);
    }
  }

  async function stop(id: number) {
    await terminalApi.stop(id).catch((err) => (error = String(err)));
    loadTerminals();
  }

  async function close(id: number) {
    await terminalApi.close(id).catch((err) => (error = String(err)));
    terminals = terminals.filter((item) => item.id !== id);
    if (selected === id) select(terminals.at(-1)?.id ?? null);
  }

  // Ereignisse des sichtbaren Terminals sofort übernehmen, nicht erst beim nächsten Abruf.
  function onEvent(id: number, e: TerminalEvent) {
    if (e.type === "url") terminals = terminals.map((item) => (item.id === id ? { ...item, url: e.url } : item));
    if (e.type === "exited")
      terminals = terminals.map((item) => (item.id === id ? { ...item, running: false, exit_code: e.code } : item));
  }

  function openInBrowser(url: string) {
    terminalApi.openInBrowser(url).catch((err) => (error = String(err)));
  }
</script>

<header>
  <h1>{t("terminal.title")}</h1>
  <span class="muted path" title={repo}>{repo}</span>
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}

<div class="term-layout">
  <aside class="card tasks" aria-label={t("terminal.tasks")}>
    <div class="tasks-head">
      <strong>{t("terminal.tasks")}</strong>
      <button class="link" onclick={loadScripts} disabled={loadingScripts}>{t("terminal.reloadScripts")}</button>
    </div>
    {#if loadingScripts && !scripts.length}
      <p class="muted small">{t("terminal.searchingScripts")}</p>
    {:else if !groups.length}
      <p class="muted small">{t("terminal.noScripts")}</p>
    {/if}
    {#each groups as group (group.source)}
      <div class="group-title">{sourceLabel[group.source]}</div>
      <ul class="task-list">
        {#each group.scripts as script (script.id)}
          {@const running = runningFor(script)}
          <li class:running={!!running}>
            <div class="task-text">
              <span class="task-name">{script.name}</span>
              {#if script.dev_server}<span class="ui-badge ui-neutral tag">{t("terminal.devServer")}</span>{/if}
              {#if script.detail}<span class="task-detail" title={script.detail}>{script.detail}</span>{/if}
            </div>
            {#if running}
              <button class="secondary small-btn" onclick={() => stop(running.id)} title={t("terminal.stop")}>■ {t("terminal.stop")}</button>
            {:else}
              <button class="secondary small-btn" onclick={() => open(script)} title={script.command}>▶ {t("terminal.start")}</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/each}
  </aside>

  <section class="work">
    <div class="tabs" role="tablist">
      {#each terminals as term (term.id)}
        <div class="tab" class:active={term.id === selected} role="tab" aria-selected={term.id === selected}>
          <button class="tab-main" onclick={() => select(term.id)} title={term.command ?? t("terminal.shellInProject")}>
            <span class="dot" class:on={term.running} class:bad={!term.running && !term.stopped && !!term.exit_code}></span>
            {term.title}
          </button>
          <button class="tab-close" onclick={() => close(term.id)} aria-label={t("terminal.closeTab", { title: term.title })} title={t("terminal.close")}>×</button>
        </div>
      {/each}
      <button class="tab-new" onclick={() => open(null)} title={t("terminal.newTerminalTitle")}>{t("terminal.newTerminal")}</button>
    </div>

    {#if current}
      <div class="status-line">
        <span class="muted">{current.command ?? t("terminal.shellInProject")} · {statusText(current)}</span>
        {#if current.running}
          <button class="link" onclick={() => stop(current.id)}>{t("terminal.stop")}</button>
        {:else if current.script}
          {@const script = scripts.find((s) => s.id === current.script)}
          {#if script}<button class="link" onclick={() => open(script)}>{t("terminal.restart")}</button>{/if}
        {/if}
        {#if preview}
          <button class="link" onclick={() => (showPreview = !showPreview)}>
            {showPreview ? t("terminal.hidePreview") : t("terminal.showPreview")}
          </button>
        {/if}
      </div>
      <div class="term-box card">
        {#key current.id}
          <XTerm id={current.id} onEvent={(e) => onEvent(current.id, e)} />
        {/key}
      </div>

      {#if preview && showPreview}
        <div class="preview card">
          <div class="preview-bar">
            <span class="ui-badge ui-ok">{t("terminal.preview")}</span>
            <span class="url" title={preview}>{preview}</span>
            <button class="secondary small-btn" onclick={() => reloadKey++}>{t("terminal.reloadPreview")}</button>
            <button class="secondary small-btn" onclick={() => openInBrowser(preview)}>{t("terminal.openInBrowser")}</button>
          </div>
          {#key `${preview}-${reloadKey}`}
            <iframe src={preview} title={t("terminal.previewFrameTitle")}></iframe>
          {/key}
        </div>
      {/if}
    {:else}
      <div class="card empty-term">
        <p><strong>{t("terminal.emptyTitle")}</strong></p>
        <p class="muted">{t("terminal.emptyHint")}</p>
        <button class="primary" onclick={() => open(null)}>{t("terminal.openTerminal")}</button>
      </div>
    {/if}
  </section>
</div>

<style>
  header { justify-content: flex-start; gap: 14px; }
  .path { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; margin-bottom: 16px; }
  .term-layout { display: grid; grid-template-columns: 260px minmax(0, 1fr); gap: 16px; align-items: start; }
  .tasks { padding: 14px; position: sticky; top: 16px; max-height: calc(100vh - 120px); overflow: auto; }
  .tasks-head { display: flex; justify-content: space-between; align-items: center; }
  .small { font-size: 12.5px; line-height: 1.5; }
  .task-list { list-style: none; margin: 0; padding: 0; }
  .task-list li { display: flex; align-items: center; gap: 8px; padding: 6px 6px; border-radius: 8px; }
  .task-list li:hover { background: #f4f4f5; }
  .task-list li.running { background: #f0fdf4; }
  .task-text { flex: 1; min-width: 0; display: flex; flex-wrap: wrap; align-items: center; gap: 4px 6px; }
  .task-name { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; font-weight: 500; }
  .task-detail { flex-basis: 100%; font-size: 11.5px; color: #71717a; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag { font-size: 10.5px; padding: 1px 7px; }
  .small-btn { font-size: 12px; padding: 4px 9px; white-space: nowrap; }
  .link { all: unset; cursor: pointer; color: #2563eb; font-size: 12.5px; }
  .link:disabled { opacity: .5; cursor: default; }
  .work { min-width: 0; display: flex; flex-direction: column; gap: 10px; }
  .tabs { display: flex; gap: 4px; flex-wrap: wrap; align-items: center; }
  .tab { display: flex; align-items: center; border: 1px solid #e4e4e7; border-radius: 8px; background: #fff; }
  .tab.active { border-color: #18181b; box-shadow: 0 0 0 1px #18181b; }
  .tab-main, .tab-close, .tab-new { all: unset; cursor: pointer; font-size: 12.5px; }
  .tab-main { display: flex; align-items: center; gap: 7px; padding: 6px 4px 6px 10px; }
  .tab-close { padding: 4px 9px 4px 6px; color: #71717a; font-size: 15px; line-height: 1; }
  .tab-close:hover { color: #dc2626; }
  .tab-new { padding: 6px 10px; color: #2563eb; }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: #a1a1aa; }
  .dot.on { background: #16a34a; }
  .dot.bad { background: #dc2626; }
  .status-line { display: flex; gap: 14px; align-items: center; font-size: 12.5px; }
  .term-box { padding: 8px 0 4px 10px; height: 360px; box-sizing: border-box; overflow: hidden; background: #fff; }
  .preview { padding: 0; overflow: hidden; }
  .preview-bar { display: flex; align-items: center; gap: 8px; padding: 8px 10px; border-bottom: 1px solid #e4e4e7; }
  .preview-bar .url { flex: 1; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  iframe { display: block; width: 100%; height: 420px; border: 0; background: #fff; }
  .empty-term { text-align: center; padding: 40px 20px; }
  .empty-term p { margin: 0 0 8px; }
  @media (prefers-color-scheme: dark) {
    .task-list li:hover { background: #27272a; }
    .task-list li.running { background: #052e16; }
    .tab { background: #18181b; border-color: #27272a; }
    .tab.active { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
    .term-box { background: #09090b; }
    .preview-bar { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .task-list li:hover { background: #27272a; }
  :global(:root[data-theme="dark"]) .task-list li.running { background: #052e16; }
  :global(:root[data-theme="dark"]) .tab { background: #18181b; border-color: #27272a; }
  :global(:root[data-theme="dark"]) .tab.active { border-color: #fafafa; box-shadow: 0 0 0 1px #fafafa; }
  :global(:root[data-theme="dark"]) .term-box { background: #09090b; }
  :global(:root[data-theme="dark"]) .preview-bar { border-color: #27272a; }

  :global(:root[data-theme="light"]) .task-list li:hover { background: #f4f4f5; }
  :global(:root[data-theme="light"]) .task-list li.running { background: #f0fdf4; }
  :global(:root[data-theme="light"]) .tab { background: #fff; border-color: #e4e4e7; }
  :global(:root[data-theme="light"]) .tab.active { border-color: #18181b; box-shadow: 0 0 0 1px #18181b; }
  :global(:root[data-theme="light"]) .term-box { background: #fff; }
  :global(:root[data-theme="light"]) .preview-bar { border-color: #e4e4e7; }
</style>
