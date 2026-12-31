<script lang="ts">
  // Der eigene Server als Ziel (ADR-0163): Zugang, Schlüssel des Servers, dann
  // ein Blick darauf. Docker kommt nur nach einem eigenen Klick dorthin.
  import { untrack } from "svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { checkupLines, emptyServer, publishApi, type Checkup, type PublishState } from "#lib/publish";

  let {
    path,
    state: current,
    onChosen,
    onBack,
  }: {
    path: string;
    state: PublishState;
    /** Der Server ist bereit, es kann losgehen. */
    onChosen: (next: PublishState) => void;
    onBack: () => void;
  } = $props();

  const old = untrack(() => (current.target?.kind === "server" ? current.target : null));
  // Solange etwas online ist, hängen Einträge und Zertifikat an dieser Adresse.
  const fixed = untrack(() => current.online);

  let server = $state({ ...(old ?? emptyServer()) });
  let password = $state("");
  let shown = $state<string | null>(null);
  let next = $state<PublishState | null>(null);
  let checkup = $state<Checkup | null>(null);
  let busy = $state<"check" | "setup" | null>(null);
  let error = $state<string | null>(null);

  const changed = $derived(!!old && !!shown && old.host === server.host.trim() && old.port === server.port && old.fingerprint !== shown);
  const lines = $derived(checkup ? checkupLines(checkup, server) : []);

  async function run(what: "check" | "setup", work: () => Promise<void>) {
    busy = what;
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
    }
  }

  async function connect() {
    const out = await publishApi.connectServer(path, { ...server, fingerprint: shown ?? "" }, password);
    password = "";
    next = out.view;
    checkup = out.checkup;
    if (out.view.target?.kind === "server") server = { ...out.view.target };
  }

  function greet(event: SubmitEvent) {
    event.preventDefault();
    run("check", async () => {
      shown = await publishApi.greetServer(server.host, server.port);
      // Derselbe Server wie beim letzten Mal, da gibt es nichts zu bestätigen.
      if (old && old.fingerprint === shown && old.host === server.host.trim() && old.port === server.port) await connect();
    });
  }

  function restart() {
    shown = null;
    checkup = null;
    error = null;
  }
</script>

<div class="form">
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if checkup}
    <h3>{t("publish.server.found")}</h3>
    <ul class="found">
      {#each lines as line (line.text)}
        <li class:bad={!line.ok}><span aria-hidden="true">{line.ok ? "✓" : "•"}</span> <span>{line.text}</span></li>
      {/each}
    </ul>
    {#if checkup.docker !== "ready" && checkup.can_install}
      <div class="notice">
        <p>{t("publish.server.docker.ask")}</p>
        <button class="ui-btn primary" disabled={!!busy} onclick={() => run("setup", async () => void (checkup = await publishApi.setUpServer(path)))}>
          {t(busy === "setup" ? "publish.server.docker.busy" : "publish.server.docker.go")}
        </button>
      </div>
    {/if}
    <div class="actions">
      {#if checkup.ready}
        <button class="ui-btn primary" disabled={!!busy} onclick={() => next && onChosen(next)}>{t("publish.next")}</button>
      {:else}
        <button class="ui-btn" disabled={!!busy} onclick={() => run("check", async () => void (checkup = await publishApi.checkServer(path)))}>
          {t(busy === "check" ? "publish.checking" : "publish.server.again")}
        </button>
      {/if}
      <button class="ui-btn" disabled={!!busy} onclick={restart}>{t("publish.back")}</button>
    </div>
  {:else if shown}
    <h3>{t(changed ? "publish.server.key.changed" : "publish.server.key")}</h3>
    <p>{t(changed ? "publish.server.key.changedHint" : "publish.server.key.hint")}</p>
    <code class="key">{shown}</code>
    <div class="actions">
      <button class="ui-btn" class:primary={!changed} disabled={!!busy} onclick={() => run("check", connect)}>{t(busy ? "publish.checking" : "publish.server.key.yes")}</button>
      <button class="ui-btn" disabled={!!busy} onclick={restart}>{t("publish.back")}</button>
    </div>
  {:else}
    <form onsubmit={greet}>
      <p class="ui-muted">{t("publish.server.form")}</p>
      <div class="row">
        <label class="grow">{t("publish.server.host")}<input class="ui-input" bind:value={server.host} placeholder="203.0.113.7" spellcheck="false" disabled={fixed} /></label>
        <label class="port">{t("publish.webspace.port")}<input class="ui-input" type="number" min="1" max="65535" bind:value={server.port} disabled={fixed} /></label>
      </div>
      <div class="row">
        <label class="grow">{t("publish.webspace.user")}<input class="ui-input" bind:value={server.user} autocomplete="off" spellcheck="false" /></label>
        <label class="grow">{t("publish.webspace.password")}<input class="ui-input" type="password" bind:value={password} autocomplete="off" /></label>
      </div>
      <span class="ui-muted hint">{t("publish.webspace.safe")}</span>
      <label>
        {t("publish.server.url")}
        <input class="ui-input" bind:value={server.url} placeholder="notizen.example.de" spellcheck="false" disabled={fixed} />
        <span class="ui-muted hint">{t(fixed ? "publish.server.urlFixed" : "publish.server.urlHint")}</span>
      </label>
      <div class="actions">
        <button class="ui-btn primary" disabled={!!busy || !server.host.trim() || !server.user.trim() || !password || !server.port || !server.url.trim()}>
          {t(busy ? "publish.checking" : "publish.webspace.check")}
        </button>
        <button type="button" class="ui-btn" onclick={onBack}>{t("publish.back")}</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .form, form { display: flex; flex-direction: column; gap: 14px; }
  h3 { font-size: 14px; margin: 0; }
  p { margin: 0; line-height: 1.5; }
  label { display: flex; flex-direction: column; gap: 6px; font-weight: 500; }
  .hint { font-size: 12px; font-weight: 400; }
  .row { display: flex; gap: 12px; }
  .grow { flex: 1; min-width: 0; }
  .port { width: 90px; }
  .actions { display: flex; gap: 10px; }
  .key { user-select: text; overflow-wrap: anywhere; }
  .found { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; line-height: 1.5; }
  .found li { display: flex; gap: 8px; }
  .bad { font-weight: 500; }
  .notice { margin: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 10px; }
</style>
