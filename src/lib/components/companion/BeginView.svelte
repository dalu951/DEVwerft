<script lang="ts">
  import { MAX_PHOTOS, type NewProduct } from "#lib/begin.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { MAX_MESSAGE } from "#lib/talk.svelte";

  // Eine Idee unterwegs aufschreiben, mit Fotos oder einer Skizze (ADR-0126).
  let { draft, online, allowed, onsend }: { draft: NewProduct; online: boolean; allowed: boolean; onsend: () => void } = $props();


  $effect(() => {
    void [draft.idea, draft.typedName];
    draft.save();
  });

  function attach(event: Event & { currentTarget: HTMLInputElement }) {
    const files = [...(event.currentTarget.files ?? [])];
    // Sonst meldet dasselbe Foto beim nächsten Mal keine Änderung.
    event.currentTarget.value = "";
    void draft.attach(files);
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    onsend();
  }
</script>

{#snippet source(label: string, camera: boolean)}
  <label class="ui-btn pick" class:off={draft.busy || draft.sent}>
    {label}
    <input type="file" accept="image/*" multiple={!camera} capture={camera ? "environment" : undefined} disabled={draft.busy || draft.sent} onchange={attach} />
  </label>
{/snippet}

<form onsubmit={submit}>
  <h1>{t("begin.title")}</h1>
  <p class="muted small">{t("begin.intro")}</p>

  {#if online && !allowed}<p class="muted small">{t("begin.off")}</p>{/if}

  <label>
    <span>{t("begin.idea")}</span>
    <!-- Unter 16px zoomt iOS beim Tippen hinein. -->
    <textarea rows="6" maxlength={MAX_MESSAGE} bind:value={draft.idea} placeholder={t("journey.new.placeholder")} readonly={draft.sent}></textarea>
  </label>
  <p class="muted small">{t("begin.speak")}</p>

  {#if draft.photos.length < MAX_PHOTOS}
    <div class="row">
      {@render source(t("begin.camera"), true)}
      {@render source(t("begin.gallery"), false)}
    </div>
  {/if}
  {#if draft.photos.length}
    <ul>
      {#each draft.photos as photo, i (photo.id)}
        <li>
          <img src="data:image/jpeg;base64,{photo.data}" alt={t("begin.photo", { nr: i + 1 })} />
          <button type="button" class="ui-btn" aria-label={t("begin.remove", { nr: i + 1 })} disabled={draft.busy || draft.sent} onclick={() => draft.detach(photo.id)}>✕</button>
        </li>
      {/each}
    </ul>
  {/if}

  <label>
    <span>{t("journey.new.name")}</span>
    <input type="text" maxlength="100" value={draft.name} oninput={(e) => (draft.typedName = e.currentTarget.value)} readonly={draft.sent} />
  </label>

  {#if draft.error}<div class="notice error" role="alert">{draft.error}</div>{/if}

  {#if draft.sent && !draft.busy}
    <p class="small" role="status">{t("begin.unsure")}</p>
    <button class="ui-btn primary" disabled={!online || !allowed}>{t("begin.again")}</button>
    <button type="button" class="ui-btn" onclick={() => draft.clear()}>{t("begin.discard")}</button>
  {:else}
    <button class="ui-btn primary" disabled={!draft.ready || !online || !allowed}>{t(draft.sent ? "begin.sending" : "begin.send")}</button>
    <p class="muted small">{t("begin.promise")}</p>
  {/if}
</form>

<style>
  form { display: grid; gap: 14px; }
  h1 { font-size: 20px; margin: 0; }
  p { margin: 0; }
  .small { font-size: 12.5px; line-height: 1.5; }
  label:not(.pick) { display: grid; gap: 6px; font-weight: 500; }
  textarea, input[type="text"] { width: 100%; box-sizing: border-box; font: inherit; font-weight: 400; font-size: 16px; }
  .ui-btn { min-height: 44px; justify-content: center; }
  .row { display: flex; flex-wrap: wrap; gap: 10px; }
  .pick { position: relative; flex: 1; display: flex; align-items: center; cursor: pointer; }
  .pick.off { opacity: 0.5; cursor: default; }
  .pick:focus-within { outline: 2px solid var(--accent); outline-offset: 2px; }
  /* Unsichtbar, aber mit Tastatur und Vorleser erreichbar. */
  .pick input { position: absolute; inset: 0; width: 100%; opacity: 0; cursor: inherit; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-wrap: wrap; gap: 10px; }
  li { position: relative; }
  li img { display: block; width: 120px; height: 120px; object-fit: cover; border-radius: 10px; border: 1px solid var(--border); }
  li .ui-btn { position: absolute; top: 0; right: 0; min-width: 44px; padding: 0; }
</style>
