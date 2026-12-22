<script lang="ts">
  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import "@xterm/xterm/css/xterm.css";
  import { openInEditor } from "$lib/files.svelte";
  import { findFileLinks, terminalApi, xtermTheme, type TerminalEvent } from "$lib/terminal";
  import { theme } from "$lib/theme.svelte";

  // Zeigt ein laufendes Terminal aus dem Backend an. Beim Einhängen kommt die
  // bisherige Ausgabe, danach alles Neue über den Kanal.
  let {
    id,
    repo,
    onEvent,
  }: { id: number; repo?: string; onEvent?: (e: TerminalEvent) => void } = $props();

  let host: HTMLDivElement;
  let activeTerm = $state.raw<Terminal | null>(null);

  // Separater Effekt für das Farbschema, damit ein Theme-Wechsel die laufende Shell nicht neu einhängt.
  $effect(() => {
    const mode = theme.mode;
    const apply = () => {
      if (activeTerm) activeTerm.options.theme = xtermTheme(theme.resolved());
    };
    void mode;
    apply();
    if (typeof matchMedia === "undefined") return;
    const mq = matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener?.("change", apply);
    return () => mq.removeEventListener?.("change", apply);
  });

  $effect(() => {
    const term = new Terminal({
      fontFamily: "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace",
      fontSize: 13,
      lineHeight: 1.2,
      cursorBlink: true,
      scrollback: 5000,
      theme: xtermTheme(theme.resolved()),
    });
    activeTerm = term;
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
    const linkProvider = repo
      ? term.registerLinkProvider({
          provideLinks(lineNumber, callback) {
            const line = term.buffer.active.getLine(lineNumber - 1)?.translateToString(true) ?? "";
            const matches = findFileLinks(line);
            if (!matches.length) {
              callback(undefined);
              return;
            }
            callback(
              matches.map((m) => ({
                range: {
                  start: { x: m.start + 1, y: lineNumber },
                  end: { x: m.end, y: lineNumber },
                },
                text: m.text,
                activate() {
                  if (repo) openInEditor(repo, m.path, m.line, m.column);
                },
              })),
            );
          },
        })
      : null;
    let alive = true;
    let queued: string[] = [];
    let ready = false;

    const handle = (e: TerminalEvent) => {
      if (!alive) return;
      if (e.type === "output") {
        if (ready) term.write(e.data);
        else queued.push(e.data);
      }
      onEvent?.(e);
    };

    terminalApi
      .attach(id, handle)
      .then((past) => {
        if (!alive) return;
        term.write(past);
        for (const chunk of queued) term.write(chunk);
        queued = [];
        ready = true;
        fitNow();
        term.focus();
      })
      .catch((err) => term.write(`\x1b[31m${String(err)}\x1b[0m\r\n`));

    const input = term.onData((data) => terminalApi.write(id, data).catch(() => {}));
    const size = term.onResize(({ cols, rows }) => terminalApi.resize(id, cols, rows).catch(() => {}));

    function fitNow() {
      if (host.clientWidth > 0 && host.clientHeight > 0) fit.fit();
    }
    const observer = new ResizeObserver(() => fitNow());
    observer.observe(host);
    fitNow();

    return () => {
      alive = false;
      activeTerm = null;
      linkProvider?.dispose();
      observer.disconnect();
      input.dispose();
      size.dispose();
      term.dispose();
    };
  });
</script>

<div class="xterm-host" bind:this={host} data-terminal={id}></div>

<style>
  .xterm-host { width: 100%; height: 100%; min-height: 0; }
  .xterm-host :global(.xterm) { height: 100%; }
  .xterm-host :global(.xterm-viewport) { background: transparent !important; }
</style>
