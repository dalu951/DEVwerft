<script lang="ts">
  import { FitAddon } from "@xterm/addon-fit";
  import { Terminal } from "@xterm/xterm";
  import "@xterm/xterm/css/xterm.css";
  import { terminalApi, type TerminalEvent } from "$lib/terminal";

  // Zeigt ein laufendes Terminal aus dem Backend an. Beim Einhängen kommt die
  // bisherige Ausgabe, danach alles Neue über den Kanal.
  let {
    id,
    onEvent,
  }: { id: number; onEvent?: (e: TerminalEvent) => void } = $props();

  let host: HTMLDivElement;

  const dark = () => window.matchMedia?.("(prefers-color-scheme: dark)").matches;
  const light = { background: "#ffffff", foreground: "#18181b", cursor: "#18181b", selectionBackground: "#bfdbfe" };
  const night = { background: "#09090b", foreground: "#e4e4e7", cursor: "#e4e4e7", selectionBackground: "#3f3f46" };

  $effect(() => {
    const term = new Terminal({
      fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
      fontSize: 13,
      lineHeight: 1.2,
      cursorBlink: true,
      scrollback: 5000,
      theme: dark() ? night : light,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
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
