<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { inboxApi, suggestAddress, type InboxSettings } from "#lib/inbox.svelte";

  let saved = $state<InboxSettings | null>(null);
  let desktop = $state(true);
  let week = $state(true);
  let repeats = $state(true);
  let push = $state(false);
  let address = $state("");
  let token = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  const dirty = $derived(
    !!saved &&
      (saved.desktop !== desktop || saved.week !== week || saved.repeats !== repeats || saved.push.enabled !== push || saved.push.address !== address.trim() || token !== ""),
  );

  function show(settings: InboxSettings) {
    saved = settings;
    desktop = settings.desktop;
    week = settings.week;
    repeats = settings.repeats;
    push = settings.push.enabled;
    address = settings.push.address;
    token = "";
  }

  async function run(action: () => Promise<string | null>) {
    busy = true;
    error = null;
    notice = null;
    try {
      notice = await action();
    } catch (err) {
      error = String(err).replace(/^Error: /, "");
    } finally {
      busy = false;
    }
  }

  const save = (nextToken: string | null) =>
    run(async () => {
      show(await inboxApi.saveSettings({ desktop, week, repeats, push, address, token: nextToken }));
      return t("inbox.saved");
    });

  run(async () => {
    show(await inboxApi.settings());
    return null;
  });
</script>

<h2>{t("inbox.settings")}</h2>
<form
  class="ui-card"
  onsubmit={(event) => {
    event.preventDefault();
    save(token.trim() || null);
  }}
>
  <label class="toggle">
    <input type="checkbox" bind:checked={desktop} disabled={busy} />
    <span>{t("inbox.desktop")}<span class="ui-muted small">{t("inbox.desktopHint")}</span></span>
  </label>
  <label class="toggle">
    <input type="checkbox" bind:checked={week} disabled={busy} />
    <span>{t("inbox.week")}<span class="ui-muted small">{t("inbox.weekHint")}</span></span>
  </label>
  <label class="toggle">
    <input type="checkbox" bind:checked={repeats} disabled={busy} />
    <span>{t("inbox.repeats")}<span class="ui-muted small">{t("inbox.repeatsHint")}</span></span>
  </label>
  <label class="toggle">
    <input type="checkbox" bind:checked={push} disabled={busy} />
    <span>{t("inbox.push")}<span class="ui-muted small">{t("inbox.pushHint")}</span></span>
  </label>
  {#if push}
    <label class="field">
      <span>{t("inbox.address")}</span>
      <span class="line">
        <input type="url" bind:value={address} placeholder="https://ntfy.sh/…" disabled={busy} />
        {#if !address.trim()}
          <button type="button" class="ui-btn" onclick={() => (address = suggestAddress())}>{t("inbox.suggest")}</button>
        {/if}
      </span>
      <span class="ui-muted small">{t("inbox.addressHint")}</span>
    </label>
    <label class="field">
      <span>{t("inbox.token")}</span>
      <span class="line">
        <input type="password" autocomplete="off" bind:value={token} disabled={busy} />
        {#if saved?.has_token}
          <button type="button" class="ui-btn" disabled={busy} onclick={() => save("")}>{t("inbox.tokenRemove")}</button>
        {/if}
      </span>
      {#if saved?.has_token}<span class="ui-muted small">{t("inbox.tokenSaved")}</span>{/if}
    </label>
    {#if saved?.push_error}
      <p class="ui-badge ui-warn wrap" role="status">{t("inbox.pushFailed", { error: saved.push_error })}</p>
    {/if}
  {/if}
  <div class="line">
    <button type="submit" class="ui-btn primary" disabled={busy || !dirty}>{t("inbox.save")}</button>
    {#if saved?.push.enabled && push && !dirty}
      <button
        type="button"
        class="ui-btn"
        disabled={busy}
        onclick={() =>
          run(async () => {
            await inboxApi.testPush();
            return t("inbox.tested");
          })}>{t("inbox.test")}</button
      >
    {/if}
    {#if notice}<span class="ui-muted" role="status">{notice}</span>{/if}
  </div>
  {#if error}<p class="ui-badge ui-err wrap" role="alert"><Pointed text={error} /></p>{/if}
</form>

<style>
  form { display: grid; gap: 16px; }
  .toggle { display: flex; gap: 10px; align-items: flex-start; cursor: pointer; }
  .toggle input { margin-top: 3px; }
  .small { display: block; margin-top: 3px; font-size: 12.5px; line-height: 1.5; max-width: 68ch; }
  .field { display: grid; gap: 6px; }
  .line { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .line input { flex: 1; min-width: 220px; max-width: 480px; }
  .wrap { white-space: pre-wrap; margin: 0; border-radius: 8px; padding: 8px 12px; }
</style>
