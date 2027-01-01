<script lang="ts">
  import { untrack } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  // Wohin soll das Produkt? Netlify, eigener Webspace oder selbst hochladen. Mit
  // eigener Datenbank: auf den eigenen Server oder als Ordner mitnehmen.
  import { t } from "#lib/i18n/index.svelte";
  import ServerForm from "#lib/components/publish/ServerForm.svelte";
  import { emptyWebspace, publishApi, targetFits, type PublishState } from "#lib/publish";

  let {
    path,
    state: current,
    onChosen,
    onFolder,
    onClose,
  }: {
    path: string;
    state: PublishState;
    /** Das Ziel steht, es kann losgehen. */
    onChosen: (next: PublishState) => void;
    onFolder: () => void;
    onClose: () => void;
  } = $props();

  const known = () => (current.target?.kind === "webspace" ? { ...current.target } : emptyWebspace());

  // Beim Erneuern eines Zugangs steht das Ziel schon fest; das Formular startet
  // bewusst mit den Anfangswerten von `current`.
  let kind = $state<"netlify" | "webspace" | "server" | null>(
    untrack(() => (targetFits(current) ? current.target!.kind : null)),
  );
  let account = $state(untrack(() => (current.target ? null : current.netlify_account)));
  let token = $state("");
  let name = $state(untrack(() => current.suggested_name));
  let space = $state(known());
  let password = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function run(work: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  function connect(event: SubmitEvent) {
    event.preventDefault();
    run(async () => {
      account = await publishApi.netlifyLogin(token);
      token = "";
      if (current.target) onChosen(await publishApi.get(path));
    });
  }

  function chooseNetlify(event: SubmitEvent) {
    event.preventDefault();
    run(async () => onChosen(await publishApi.chooseNetlify(path, name)));
  }

  function connectWebspace(event: SubmitEvent) {
    event.preventDefault();
    run(async () => {
      const { host, port, user, folder, url } = space;
      const next = await publishApi.connectWebspace(path, { host, port, user, folder, url, fingerprint: null }, password);
      password = "";
      onChosen(next);
    });
  }

  function back() {
    error = null;
    if (targetFits(current) || kind === null) onClose();
    else kind = null;
  }
</script>

<div class="form">
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if kind === null}
    <h3>{t("publish.where")}</h3>
    <ul class="choices">
      {#if current.server}
        <li>
          <div class="grow">
            <strong>{t("publish.server")}</strong> <span class="ui-badge ui-ok">{t("publish.recommended")}</span>
            <p class="ui-muted">{t("publish.server.hint")}</p>
          </div>
          <button class="ui-btn primary" onclick={() => (kind = "server")} aria-label={`${t("publish.choose")}: ${t("publish.server")}`}>{t("publish.choose")}</button>
        </li>
      {:else}
        <li>
          <div class="grow">
            <strong>{t("publish.netlify")}</strong> <span class="ui-badge ui-ok">{t("publish.recommended")}</span>
            <p class="ui-muted">{t("publish.netlify.hint")}</p>
          </div>
          <button class="ui-btn primary" onclick={() => (kind = "netlify")} aria-label={`${t("publish.choose")}: ${t("publish.netlify")}`}>{t("publish.choose")}</button>
        </li>
        <li>
          <div class="grow"><strong>{t("publish.webspace")}</strong><p class="ui-muted">{t("publish.webspace.hint")}</p></div>
          <button class="ui-btn" onclick={() => (kind = "webspace")} aria-label={`${t("publish.choose")}: ${t("publish.webspace")}`}>{t("publish.choose")}</button>
        </li>
      {/if}
      <li>
        <div class="grow"><strong>{t("publish.folder")}</strong><p class="ui-muted">{t(current.server ? "publish.folder.serverHint" : "publish.folder.hint")}</p></div>
        <button class="ui-btn" onclick={onFolder} aria-label={`${t("publish.choose")}: ${t("publish.folder")}`}>{t("publish.choose")}</button>
      </li>
    </ul>
    <div class="actions"><button class="ui-btn" onclick={onClose}>{t("publish.cancel")}</button></div>
  {:else if kind === "server"}
    <ServerForm {path} state={current} {onChosen} onBack={back} />
  {:else if kind === "netlify" && !account}
    <form onsubmit={connect}>
      <ol>
        <li>{t("publish.netlify.step1")} <button type="button" class="ui-btn small" onclick={() => run(publishApi.netlifyHelp)}>{t("publish.netlify.open")}</button></li>
        <li>{t("publish.netlify.step2")}</li>
        <li>{t("publish.netlify.step3")}</li>
      </ol>
      <label>
        {t("publish.netlify.token")}
        <input class="ui-input" type="password" autocomplete="off" bind:value={token} />
        <span class="ui-muted hint">{t("publish.netlify.safe")}</span>
      </label>
      <div class="actions">
        <button class="ui-btn primary" disabled={busy || !token.trim()}>{t(busy ? "publish.checking" : "publish.netlify.connect")}</button>
        <button type="button" class="ui-btn" onclick={back}>{t("publish.back")}</button>
      </div>
    </form>
  {:else if kind === "netlify"}
    <form onsubmit={chooseNetlify}>
      <p class="account">
        <span class="ui-badge ui-ok">{t("publish.netlify.connected", { account: account ?? "" })}</span>
        <button type="button" class="link" onclick={() => (account = null)}>{t("publish.netlify.other")}</button>
      </p>
      <label>
        {t("publish.netlify.name")}
        <span class="address"><input class="ui-input" bind:value={name} maxlength="40" spellcheck="false" /> .netlify.app</span>
        <span class="ui-muted hint">{t("publish.netlify.nameHint")}</span>
      </label>
      <div class="actions">
        <button class="ui-btn primary" disabled={busy || !name.trim()}>{t("publish.next")}</button>
        <button type="button" class="ui-btn" onclick={back}>{t("publish.back")}</button>
      </div>
    </form>
  {:else}
    <form onsubmit={connectWebspace}>
      <p class="ui-muted">{t("publish.webspace.intro")}</p>
      <div class="row">
        <label class="grow">{t("publish.webspace.host")}<input class="ui-input" bind:value={space.host} placeholder="ssh.anbieter.de" spellcheck="false" /></label>
        <label class="port">{t("publish.webspace.port")}<input class="ui-input" type="number" min="1" max="65535" bind:value={space.port} /></label>
      </div>
      <div class="row">
        <label class="grow">{t("publish.webspace.user")}<input class="ui-input" bind:value={space.user} autocomplete="off" spellcheck="false" /></label>
        <label class="grow">{t("publish.webspace.password")}<input class="ui-input" type="password" bind:value={password} autocomplete="off" /></label>
      </div>
      <span class="ui-muted hint">{t("publish.webspace.safe")}</span>
      <label>
        {t("publish.webspace.folder")}
        <input class="ui-input" bind:value={space.folder} placeholder="htdocs" spellcheck="false" />
        <span class="ui-muted hint">{t("publish.webspace.folderHint")}</span>
      </label>
      <label>{t("publish.webspace.url")}<input class="ui-input" bind:value={space.url} spellcheck="false" /></label>
      <div class="actions">
        <button class="ui-btn primary" disabled={busy || !space.host.trim() || !space.user.trim() || !password || !space.port}>
          {t(busy ? "publish.checking" : "publish.webspace.check")}
        </button>
        <button type="button" class="ui-btn" onclick={back}>{t("publish.back")}</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .form, form { display: flex; flex-direction: column; gap: 14px; }
  h3 { font-size: 14px; margin: 0; }
  p { margin: 0; line-height: 1.5; }
  .choices { list-style: none; margin: 0; padding: 0; }
  .choices li { display: flex; gap: 16px; align-items: center; padding: 14px 0; border-top: 1px solid var(--border); }
  .choices p { margin-top: 4px; font-size: 13px; }
  .grow { flex: 1; min-width: 0; }
  ol { margin: 0; padding-left: 20px; line-height: 1.7; }
  ol li { padding: 3px 0; }
  .small { padding: 3px 10px; margin-left: 6px; }
  label { display: flex; flex-direction: column; gap: 6px; font-weight: 500; }
  .hint { font-size: 12px; font-weight: 400; }
  .row { display: flex; gap: 12px; }
  .port { width: 90px; }
  .address { display: flex; align-items: center; gap: 6px; font-weight: 400; }
  .address input { flex: 1; min-width: 0; }
  .account { display: flex; align-items: center; gap: 12px; }
  .link { font: inherit; font-size: 13px; background: none; border: 0; padding: 0; color: var(--accent); cursor: pointer; text-decoration: underline; }
  .actions { display: flex; gap: 10px; }
  .notice { margin: 0; }
</style>
