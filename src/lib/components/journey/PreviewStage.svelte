<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { keyAction, layers, spotName, type PreviewSession, type Scene } from "#lib/preview.svelte";

  // Das Bild des Produkts. Über jedem Element liegt eine Schaltfläche, unter
  // „Benutzen“ eine einzige, die Klicks und Tasten weitergibt.
  let { session, scene, using }: { session: PreviewSession; scene: Scene; using: boolean } = $props();

  const order = $derived(layers(scene.elements));
  const percent = (value: number, of: number) => `${(value / of) * 100}%`;

  function wheel(event: WheelEvent) {
    event.preventDefault();
    // Manche Mäuse zählen in Zeilen statt in Bildpunkten.
    const by = event.deltaMode === 1 ? event.deltaY * 30 : event.deltaY;
    if (by) void session.act({ do: "scroll", by });
  }

  function click(event: MouseEvent & { currentTarget: HTMLElement }) {
    // Ein Klick ohne Zeiger kommt von der Tastatur und ist schon als Taste angekommen.
    if (event.detail === 0) return;
    const box = event.currentTarget.getBoundingClientRect();
    void session.act({
      do: "click",
      x: ((event.clientX - box.left) / box.width) * scene.width,
      y: ((event.clientY - box.top) / box.height) * scene.height,
    });
  }

  function key(event: KeyboardEvent) {
    const action = keyAction(event);
    if (!action) return;
    event.preventDefault();
    void session.act(action);
  }
</script>

<div class="room">
  <div class="frame" class:phone={scene.phone} style:--w={scene.width} style:--h={scene.height} onwheel={wheel}>
    <img src={scene.picture} alt={t("preview.picture")} draggable="false" />
    {#if using}
      <button type="button" class="use" aria-label={t("preview.use")} onclick={click} onkeydown={key} onkeyup={(e) => e.preventDefault()}></button>
    {/if}
    {#each scene.elements as element (element.id)}
      {@const pins = session.pinsHere(element)}
      {@const chosen = session.selected?.id === element.id}
      {#if !using || pins.length}
        <svelte:element
          this={using ? "span" : "button"}
          type={using ? undefined : "button"}
          role={using ? undefined : "button"}
          class="spot"
          class:chosen
          class:pinned={pins.length > 0}
          class:passive={using}
          aria-label={using ? undefined : spotName(element)}
          aria-pressed={using ? undefined : chosen}
          title={using ? undefined : spotName(element)}
          style:left={percent(element.x, scene.width)}
          style:top={percent(element.y, scene.height)}
          style:width={percent(element.w, scene.width)}
          style:height={percent(element.h, scene.height)}
          style:z-index={order.get(element.id)}
          onclick={using ? undefined : () => session.select(element.id)}
        >
          {#if pins.length}<span class="number" class:inside={element.y < 24}>{pins.map((p) => p.number).join(", ")}</span>{/if}
        </svelte:element>
      {/if}
    {/each}
  </div>
</div>

<style>
  .room { container-type: size; flex: 1; min-height: 0; display: grid; place-items: center; }
  .frame {
    position: relative; isolation: isolate; overflow: hidden; box-sizing: border-box; background: var(--surface);
    width: min(100cqw, 100cqh * var(--w) / var(--h), var(--w) * 1px); aspect-ratio: var(--w) / var(--h);
    box-shadow: 0 0 0 1px var(--border), 0 8px 30px rgba(0, 0, 0, 0.12); border-radius: 6px;
  }
  .frame.phone { border-radius: 18px; }
  img { display: block; width: 100%; height: 100%; user-select: none; }
  .use, .spot { all: unset; position: absolute; box-sizing: border-box; }
  .use { inset: 0; cursor: default; }
  .use:focus-visible { outline: 3px solid var(--accent); outline-offset: -3px; }
  .spot { cursor: pointer; border-radius: 3px; outline-offset: -1px; }
  .spot.passive { pointer-events: none; }
  .spot:hover { outline: 2px dashed var(--accent); }
  .spot.pinned { outline: 2px solid #e11d48; }
  .spot.chosen { outline: 3px solid var(--accent); box-shadow: 0 0 0 5px var(--surface); }
  .spot:focus-visible { outline: 3px solid var(--accent); }
  .number {
    position: absolute; left: -1px; bottom: 100%; padding: 0 6px; border-radius: 4px 4px 0 0;
    background: #e11d48; color: #fff; font-size: 12px; font-weight: 700; line-height: 18px;
  }
  .number.inside { left: auto; right: 0; top: 0; bottom: auto; border-radius: 0 0 0 4px; }
</style>
