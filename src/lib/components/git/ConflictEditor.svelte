<script lang="ts">
  import { sideLabels, sync, type ConflictFile, type SyncState } from "$lib/git";

  // Laufender Merge oder Rebase: Konflikte Abschnitt für Abschnitt lösen,
  // dann abschließen oder alles abbrechen.
  let {
    repo,
    status,
    busy,
    run,
  }: {
    repo: string;
    status: SyncState;
    busy: boolean;
    run: (action: () => Promise<string | void>) => void;
  } = $props();

  type Choice = "ours" | "theirs" | "both" | "both-reverse" | "custom" | null;

  let selected = $state<string | null>(null);
  let file = $state<ConflictFile | null>(null);
  let choices = $state<Choice[]>([]);
  let custom = $state<string[]>([]);
  let loadError = $state<string | null>(null);

  const labels = $derived(sideLabels(status));
  const verb = $derived(status.operation === "rebase" ? "Rebase" : status.operation === "merge" ? "Merge" : "Vorgang");
  const conflictCount = $derived(file ? file.segments.filter((s) => s.kind === "conflict").length : 0);
  const open = $derived(choices.filter((c) => c === null).length);

  $effect(() => {
    // Auswahl folgt der Konfliktliste: erste offene Datei wählen.
    const list = status.conflicts;
    if (!selected || !list.includes(selected)) {
      selected = list[0] ?? null;
    }
  });

  $effect(() => {
    const path = selected;
    file = null;
    loadError = null;
    if (!path) return;
    sync.conflictFile(repo, path).then(
      (f) => {
        if (selected !== path) return;
        file = f;
        choices = f.segments.map((s) => (s.kind === "conflict" ? null : "custom"));
        custom = f.segments.map((s) => (s.kind === "conflict" ? "" : s.text));
      },
      (err) => (loadError = String(err)),
    );
  });

  function pick(i: number, choice: Choice) {
    const seg = file!.segments[i];
    if (seg.kind !== "conflict") return;
    choices[i] = choice;
    custom[i] =
      choice === "ours" ? seg.ours
      : choice === "theirs" ? seg.theirs
      : choice === "both" ? seg.ours + seg.theirs
      : choice === "both-reverse" ? seg.theirs + seg.ours
      : custom[i];
  }

  function edit(i: number, text: string) {
    custom[i] = text;
    choices[i] = "custom";
  }

  function result(): string {
    return custom.join("");
  }

  const save = () => {
    const path = selected!;
    run(async () => {
      await sync.resolve(repo, path, result());
      return `${path} gelöst.`;
    });
  };
  const whole = (theirs: boolean) => {
    const path = selected!;
    run(async () => {
      await sync.resolveSide(repo, path, theirs);
      return `${path}: ${theirs ? labels.theirs : labels.ours} übernommen.`;
    });
  };
  const finish = () =>
    run(async () => {
      const outcome = await sync.continue(repo);
      if (outcome.outcome === "conflicts") return `Weiter zum nächsten Commit: ${outcome.files.length} Datei(en) mit Konflikten.`;
      return `${verb} abgeschlossen.`;
    });
  const abort = () =>
    run(async () => {
      await sync.abort(repo);
      return `${verb} abgebrochen, der alte Stand ist wiederhergestellt.`;
    });

  const rows = (text: string) => Math.min(14, Math.max(2, text.split("\n").length));
</script>

<section class="card op" aria-label="Laufender Vorgang">
  <div class="op-head">
    <div>
      <strong>{verb} läuft</strong>
      {#if status.incoming}<span class="muted">· {status.operation === "rebase" ? "Commit" : "eingehend"}: {status.incoming}</span>{/if}
      {#if status.step}<span class="muted">· Schritt {status.step[0]} von {status.step[1]}</span>{/if}
      <p class="muted small">
        {#if status.conflicts.length}
          {status.conflicts.length === 1 ? "Eine Datei braucht" : `${status.conflicts.length} Dateien brauchen`} deine Entscheidung. Bis dahin ist nichts endgültig.
        {:else}
          Alle Konflikte sind gelöst. Schließe den {verb} jetzt ab.
        {/if}
      </p>
    </div>
    <div class="op-actions">
      <button class="secondary" onclick={abort} disabled={busy}>Abbrechen</button>
      <button class="primary" onclick={finish} disabled={busy || status.conflicts.length > 0}>
        {status.operation === "rebase" ? "Fortsetzen" : "Abschließen"}
      </button>
    </div>
  </div>

  {#if status.conflicts.length}
    <div class="editor">
      <div class="tabs" role="tablist" aria-label="Dateien mit Konflikten">
        {#each status.conflicts as path (path)}
          <button role="tab" aria-selected={selected === path} class:on={selected === path} onclick={() => (selected = path)}>
            <span class="dot" aria-hidden="true"></span>{path}
          </button>
        {/each}
      </div>

      <div class="file">
        {#if loadError}
          <p class="notice error">{loadError}</p>
        {:else if !file}
          <p class="muted">Lade …</p>
        {:else}
          <div class="file-head">
            <span class="mono">{file.path}</span>
            <span class="spacer"></span>
            <button class="secondary" onclick={() => whole(false)} disabled={busy}>Ganz: {labels.ours}{file.ours === null ? " (gelöscht)" : ""}</button>
            <button class="secondary" onclick={() => whole(true)} disabled={busy}>Ganz: {labels.theirs}{file.theirs === null ? " (gelöscht)" : ""}</button>
          </div>
          {#if file.binary}
            <p class="muted">Binärdatei: wähle eine der beiden Fassungen.</p>
          {:else if conflictCount === 0}
            <p class="muted">In der Datei stehen keine Konfliktmarker (z. B. auf einer Seite gelöscht). Wähle eine ganze Fassung oder bearbeite sie unten.</p>
            <textarea class="mono" rows={rows(custom.join(""))} value={custom.join("")} oninput={(e) => { custom = [(e.target as HTMLTextAreaElement).value]; choices = ["custom"]; }} aria-label="Inhalt"></textarea>
            <p><button class="primary" onclick={save} disabled={busy}>Als gelöst markieren</button></p>
          {:else}
            {#each file.segments as seg, i}
              {#if seg.kind === "text"}
                <pre class="ctx">{seg.text.split("\n").length > 8 ? seg.text.split("\n").slice(0, 3).join("\n") + "\n…\n" + seg.text.split("\n").slice(-4).join("\n") : seg.text}</pre>
              {:else}
                <div class="hunk" class:done={choices[i] !== null}>
                  <div class="sides" class:three={seg.base !== null}>
                    <div class="side ours">
                      <div class="label">{labels.ours}</div>
                      <pre>{seg.ours || "(leer)"}</pre>
                    </div>
                    {#if seg.base !== null}
                      <div class="side base">
                        <div class="label">Ursprung</div>
                        <pre>{seg.base || "(leer)"}</pre>
                      </div>
                    {/if}
                    <div class="side theirs">
                      <div class="label">{labels.theirs}</div>
                      <pre>{seg.theirs || "(leer)"}</pre>
                    </div>
                  </div>
                  <div class="choose" role="group" aria-label="Lösung wählen">
                    <button class:on={choices[i] === "ours"} onclick={() => pick(i, "ours")}>{labels.ours}</button>
                    <button class:on={choices[i] === "theirs"} onclick={() => pick(i, "theirs")}>{labels.theirs}</button>
                    <button class:on={choices[i] === "both"} onclick={() => pick(i, "both")}>Beide</button>
                    <button class:on={choices[i] === "both-reverse"} onclick={() => pick(i, "both-reverse")}>Beide, umgekehrt</button>
                  </div>
                  {#if choices[i] !== null}
                    <textarea class="mono" rows={rows(custom[i])} value={custom[i]} oninput={(e) => edit(i, (e.target as HTMLTextAreaElement).value)} aria-label="Ergebnis"></textarea>
                  {/if}
                </div>
              {/if}
            {/each}
            <div class="save">
              <span class="muted small">{open ? `${open} von ${conflictCount} Abschnitten offen` : "Alle Abschnitte entschieden"}</span>
              <button class="primary" onclick={save} disabled={busy || open > 0}>Als gelöst markieren</button>
            </div>
          {/if}
        {/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .op { border-color: #fcd34d; background: #fffbeb; padding: 14px 16px; margin-bottom: 16px; }
  .op-head { display: flex; justify-content: space-between; gap: 16px; align-items: flex-start; }
  .op-head p { margin: 4px 0 0; }
  .op-actions { display: flex; gap: 8px; }
  .editor { margin-top: 12px; }
  .tabs { display: flex; gap: 6px; flex-wrap: wrap; margin-bottom: 8px; }
  .tabs button { display: inline-flex; align-items: center; gap: 6px; border: 1px solid #fcd34d; background: transparent; border-radius: 8px; padding: 4px 10px; cursor: pointer; color: inherit; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  .tabs button.on { background: #fff; border-color: #f59e0b; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: #f59e0b; flex: none; }
  .file { background: #fff; border: 1px solid #e4e4e7; border-radius: 10px; padding: 12px; min-width: 0; }
  .file-head { display: flex; gap: 8px; align-items: center; margin-bottom: 10px; flex-wrap: wrap; }
  .spacer { flex: 1; }
  .mono, pre { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  pre { margin: 0; white-space: pre-wrap; word-break: break-word; }
  pre.ctx { color: #71717a; padding: 6px 10px; }
  .hunk { border: 1px solid #fcd34d; border-radius: 8px; margin: 6px 0; overflow: hidden; }
  .hunk.done { border-color: #86efac; }
  .sides { display: grid; grid-template-columns: 1fr 1fr; }
  .sides.three { grid-template-columns: 1fr 0.8fr 1fr; }
  .side { padding: 6px 10px; min-width: 0; }
  .side + .side { border-left: 1px solid #e4e4e7; }
  .side.ours { background: #eff6ff; }
  .side.base { background: #fafafa; }
  .side.theirs { background: #f0fdf4; }
  .label { font-size: 11px; font-weight: 600; color: #52525b; margin-bottom: 4px; text-transform: uppercase; letter-spacing: 0.03em; }
  .choose { display: flex; gap: 6px; padding: 8px 10px; border-top: 1px solid #e4e4e7; flex-wrap: wrap; }
  .choose button { border: 1px solid #d4d4d8; background: #fff; border-radius: 999px; padding: 3px 12px; font-size: 12.5px; cursor: pointer; color: inherit; }
  .choose button.on { background: #18181b; color: #fff; border-color: #18181b; }
  textarea { display: block; width: 100%; box-sizing: border-box; border: 0; border-top: 1px solid #e4e4e7; padding: 8px 10px; resize: vertical; background: #fff; color: inherit; }
  .file > textarea { border: 1px solid #e4e4e7; border-radius: 8px; }
  .save { display: flex; justify-content: flex-end; align-items: center; gap: 12px; margin-top: 10px; }
  .muted { color: #71717a; }
  .small { font-size: 12px; }
  @media (prefers-color-scheme: dark) {
    .op { background: #1c1917; border-color: #78350f; }
    .file, textarea, .choose button { background: #18181b; border-color: #27272a; }
    .side.ours { background: #172554; }
    .side.base { background: #18181b; }
    .side.theirs { background: #052e16; }
    .side + .side, .choose, textarea { border-color: #27272a; }
    .choose button.on { background: #fafafa; color: #18181b; }
    .label { color: #a1a1aa; }
  }
</style>
