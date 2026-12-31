<script lang="ts" module>
  import { SvelteSet } from "svelte/reactivity";

  // Alle sichtbaren Felder. Dateien zieht man über das Fenster, nicht über ein
  // Element: Nur Tauri kennt ihre Pfade.
  interface Zone {
    box: () => HTMLElement | null;
    open: () => boolean;
    over: (on: boolean) => void;
    drop: (paths: string[]) => void;
  }
  const zones = new SvelteSet<Zone>();
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open } from "@tauri-apps/plugin-dialog";
  import { attachmentsApi, hidesContent, pastedFiles, targetOf, type AttachmentDraft } from "#lib/attachments.svelte";
  import type { HarnessKind } from "#lib/harness";
  import { t } from "#lib/i18n/index.svelte";
  import { harnessLabels, models } from "#lib/models";

  let {
    draft,
    harness,
    disabled = false,
    children,
  }: {
    draft: AttachmentDraft;
    /** Der Agent, der die Dateien bekommt. */
    harness: HarnessKind | null;
    disabled?: boolean;
    /** Das Textfeld, zu dem die Dateien gehören. */
    children?: Snippet;
  } = $props();

  // Nur Windows meldet beim Ziehen Bildpunkte des Geräts, die anderen Systeme
  // schon die der Seite.
  const devicePixels = globalThis.navigator?.platform?.startsWith("Win") ? window.devicePixelRatio : 1;

  let box = $state<HTMLElement | null>(null);
  let over = $state(false);

  const hasImage = $derived(draft.files.some((f) => f.kind === "image"));
  const unreadable = $derived(draft.files.filter((f) => f.kind === "other").map((f) => f.name));

  type Sight =
    | { state: "fine" }
    | { state: "checking" | "blind" | "unclear"; model: string; profile: string }
    | { state: "agents-model"; agent: string };
  let sight = $state<Sight>({ state: "fine" });
  let turn = 0;

  $effect(() => {
    sight = { state: "fine" };
    if (hasImage && harness) look(harness, false);
  });

  /** Kommen Bilder bei diesem Modell an? Ein ungeprüftes wird kurz ausprobiert. */
  async function look(kind: HarnessKind, again: boolean) {
    const mine = ++turn;
    const set = (next: Sight) => {
      if (mine === turn) sight = next;
    };
    try {
      let sees = await attachmentsApi.images(kind);
      const settings = await models.settings();
      const profile = settings.profiles.find((p) => p.id === settings.use_for[kind]);
      if (sees === true) return set({ state: "fine" });
      if (!profile) return set({ state: "agents-model", agent: harnessLabels.find((b) => b.kind === kind)?.label ?? kind });
      const about = { model: profile.model, profile: profile.id };
      if (sees === null || again) {
        set({ state: "checking", ...about });
        sees = await attachmentsApi.checkImages(profile.id).catch(() => null);
      }
      set(sees ? { state: "fine" } : { state: sees === false ? "blind" : "unclear", ...about });
    } catch {
      // Ohne Auskunft bleibt es beim Auftrag, wie er ist.
    }
  }

  async function pick() {
    const chosen = await open({ multiple: true });
    if (chosen) await draft.addPaths([chosen].flat());
  }

  function paste(event: ClipboardEvent) {
    if (disabled) return;
    const files = pastedFiles(event.clipboardData);
    if (files.length > 0) void draft.addFiles(files);
    else if (hidesContent(event.clipboardData)) void draft.addClipboard();
    else return;
    event.preventDefault();
  }

  $effect(() => {
    const zone: Zone = {
      box: () => box,
      open: () => !disabled,
      over: (on) => (over = on),
      drop: (paths) => void draft.addPaths(paths),
    };
    zones.add(zone);
    // Das erste Feld hört für alle zu, sonst käme jede Datei mehrfach an.
    let stop: (() => void) | undefined;
    let gone = false;
    try {
      getCurrentWebview()
        .onDragDropEvent(({ payload }) => {
          if (zones.values().next().value !== zone) return;
          const visible = [...zones]
            .filter((z) => z.open() && z.box()?.offsetParent)
            .map((z) => ({ zone: z, rect: z.box()!.getBoundingClientRect() }));
          const target =
            payload.type === "leave"
              ? null
              : targetOf(visible, payload.position.x, payload.position.y, devicePixels);
          for (const z of zones) z.over(payload.type !== "drop" && z === target?.zone);
          if (payload.type === "drop") target?.zone.drop(payload.paths);
        })
        .then((off) => (gone ? off() : (stop = off)))
        .catch(() => {});
    } catch {
      // Außerhalb der App (z. B. im Browser) gibt es kein Hineinziehen.
    }
    return () => {
      gone = true;
      zones.delete(zone);
      stop?.();
    };
  });
</script>

<div class={["attach", over && "over"]} role="group" aria-label={t("attach.label")} bind:this={box} onpaste={paste}>
  {@render children?.()}

  {#if draft.files.length > 0}
    <ul>
      {#each draft.files as file (file.name)}
        <li>
          {#if draft.previews[file.name]}
            <img src={draft.previews[file.name]} alt="" />
          {:else}
            <span class="type" aria-hidden="true">{file.name.split(".").pop()?.slice(0, 4)}</span>
          {/if}
          <span class="name" title={file.name}>{file.name}</span>
          <button
            type="button"
            onclick={() => draft.remove(file.name)}
            {disabled}
            aria-label={t("attach.remove", { name: file.name })}>✕</button
          >
        </li>
      {/each}
    </ul>
  {/if}

  <div aria-live="polite" class="notes">
    {#each draft.problems as problem, i (`${i}:${problem}`)}<p class="problem">{problem}</p>{/each}
    {#if unreadable.length > 0}<p class="warn">{t("attach.binary", { names: unreadable.join(", ") })}</p>{/if}
    {#if sight.state === "blind"}
      <p class="warn">{t("attach.blind", { model: sight.model })}</p>
    {:else if sight.state === "checking"}
      <p class="ui-muted">{t("attach.checking", { model: sight.model })}</p>
    {:else if sight.state === "unclear"}
      <p class="warn">
        {t("attach.unclear", { model: sight.model })}
        <button type="button" class="ui-btn" onclick={() => harness && look(harness, true)}>{t("attach.again")}</button>
      </p>
    {:else if sight.state === "agents-model"}
      <p class="ui-muted">{t("attach.agentsModel", { agent: sight.agent })}</p>
    {/if}
  </div>

  <div class="add">
    <button type="button" class="ui-btn" onclick={pick} {disabled}>{t("attach.add")}</button>
    <span class="ui-muted">
      {over ? t("attach.drop") : draft.pending > 0 ? t("attach.busy") : t(draft.files.length > 0 ? "attach.local" : "attach.hint")}
    </span>
  </div>
</div>

<style>
  .attach { display: flex; flex-direction: column; gap: 8px; border-radius: 10px; flex: 1; min-width: 0; }
  .attach.over { outline: 2px dashed var(--accent); outline-offset: 6px; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: 8px; }
  li { display: flex; align-items: center; gap: 8px; max-width: 260px; border: 1px solid var(--border); border-radius: 8px; padding: 4px; background: var(--surface); }
  img, .type { width: 40px; height: 40px; border-radius: 5px; flex: none; }
  img { object-fit: cover; }
  .type { display: grid; place-items: center; background: var(--neutral-bg); color: var(--neutral-fg); font-size: 11px; text-transform: uppercase; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; color: var(--text); }
  li button { all: unset; cursor: pointer; padding: 6px 8px; color: var(--text-muted); font-size: 12px; border-radius: 5px; }
  li button:hover { color: var(--text); }
  li button:focus-visible { outline: 2px solid var(--accent); }
  .notes { display: contents; }
  .notes p { margin: 0; font-size: 13px; line-height: 1.5; }
  .problem { color: var(--err-fg); }
  .warn { background: var(--warn-bg); color: var(--warn-fg); border-radius: 8px; padding: 8px 12px; }
  .add { display: flex; align-items: center; gap: 10px; font-size: 12px; }
  .add .ui-btn, .warn .ui-btn { font-size: 12px; padding: 4px 10px; white-space: nowrap; }
</style>
