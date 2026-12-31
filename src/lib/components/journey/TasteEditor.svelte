<script lang="ts">
  // Die Liste der Vorlieben ansehen und ändern (ADR-0146).
  import Dialog from "#lib/components/Dialog.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { tasteApi, type Liking } from "#lib/taste";

  let { open, likings, onChange, onClose }: { open: boolean; likings: Liking[]; onChange: (likings: Liking[]) => void; onClose: () => void } = $props();

  const uid = $props.id();
  let drafts = $state<Record<string, string>>({});
  let added = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function change(work: () => Promise<Liking[]>): Promise<boolean> {
    busy = true;
    error = null;
    try {
      onChange(await work());
      return true;
    } catch (err) {
      error = String(err);
      return false;
    } finally {
      busy = false;
    }
  }

  async function save(event: SubmitEvent, id: string) {
    event.preventDefault();
    if (await change(() => tasteApi.edit(id, drafts[id]))) delete drafts[id];
  }

  async function add(event: SubmitEvent) {
    event.preventDefault();
    if (await change(() => tasteApi.add(added))) added = "";
  }

  function close() {
    drafts = {};
    error = null;
    onClose();
  }
</script>

<Dialog {open} label={t("taste.title")} onClose={close}>
  <h2>{t("taste.title")}</h2>
  <p class="ui-muted">{t("taste.about")}</p>
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if likings.length}
    <ul>
      {#each likings as liking, i (liking.id)}
        {@const draft = drafts[liking.id] ?? liking.text}
        <li>
          <form onsubmit={(e) => save(e, liking.id)}>
            <input type="text" maxlength="160" aria-label={t("taste.entry", { number: i + 1 })} value={draft} oninput={(e) => (drafts[liking.id] = e.currentTarget.value)} />
            {#if draft !== liking.text}<button class="ui-btn primary" disabled={busy || !draft.trim()}>{t("taste.save")}</button>{/if}
            <button type="button" class="ui-btn" aria-label={t("taste.remove", { text: liking.text })} disabled={busy} onclick={() => change(() => tasteApi.remove(liking.id))}>✕</button>
          </form>
        </li>
      {/each}
    </ul>
  {:else}
    <p>{t("taste.none")}</p>
  {/if}
  <form class="new" onsubmit={add}>
    <label for="{uid}-new">{t("taste.new")}</label>
    <input id="{uid}-new" type="text" maxlength="160" bind:value={added} placeholder={t("taste.placeholder")} />
    <button class="ui-btn" disabled={busy || !added.trim()}>{t("taste.add")}</button>
  </form>
  <p class="ui-muted small">{t("taste.privacy")}</p>
  <div class="end"><button type="button" class="ui-btn" onclick={close}>{t("taste.close")}</button></div>
</Dialog>

<style>
  h2 { font-size: 17px; margin: 0 0 6px; }
  p { margin: 0 0 14px; line-height: 1.5; }
  .small { font-size: 12px; }
  ul { list-style: none; margin: 0 0 14px; padding: 0; display: grid; gap: 8px; }
  form { display: flex; align-items: center; gap: 8px; }
  input { flex: 1; min-width: 0; }
  .new { flex-wrap: wrap; margin-bottom: 14px; }
  .new label { flex-basis: 100%; font-weight: 500; }
  .end { display: flex; justify-content: flex-end; }
</style>
