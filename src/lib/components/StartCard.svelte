<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // „Was noch fehlt“ (ADR-0104): Git, Node.js und Agent installieren, anmelden.
  // Ist alles da, bleibt die Karte unsichtbar.
  import { hooksConsent, type HarnessKind } from "#lib/harness";
  import { said, t } from "#lib/i18n/index.svelte";
  import {
    WAYS,
    agentFor,
    downloadSize,
    megabytes,
    standing,
    toolbox,
    type InstallStatus,
    type LoginStatus,
    type Overview,
    type Page,
    type Way,
  } from "#lib/toolbox";

  let {
    building = false,
    preferred = null,
    only = false,
    onModels,
    onChanged,
    ready = $bindable(null),
    suggested = $bindable(null),
  }: {
    /** Nur Agenten zählen, die für „Mein Produkt“ taugen. */
    building?: boolean;
    preferred?: HarnessKind | null;
    /** Ein angefangenes Produkt braucht genau `preferred`, und dessen Anmeldung gilt nicht mehr. */
    only?: boolean;
    onModels: () => void;
    /** Etwas wurde installiert oder angemeldet. */
    onChanged?: () => void;
    /** null, solange noch nachgesehen wird. */
    ready?: boolean | null;
    /** Der Agent, mit dem es losgehen kann. */
    suggested?: HarnessKind | null;
  } = $props();

  const uid = $props.id();
  let overview = $state<Overview | null>(null);
  let status = $state<InstallStatus | null>(null);
  let login = $state<LoginStatus | null>(null);
  let looking = $state(false);
  let busy = $state(false);
  let stopping = $state(false);
  let error = $state<string | null>(null);
  let way = $state<Way>("claude");
  let usage = $state(false);
  let code = $state("");
  /** Eben neu angemeldet. */
  let renewed = $state(false);
  /** Hier ging etwas voran, dann sagt die Karte am Ende auch, dass alles da ist. */
  let worked = $state(false);

  const now = $derived(overview ? standing(overview, building, preferred, only) : null);
  const agent = $derived(now?.agent?.kind ?? (only && preferred ? preferred : agentFor(way)));
  // Der Agent hält sich manchmal noch für angemeldet, obwohl der Anbieter ihn abweist.
  const again = $derived(only && !renewed && !!now?.ready);
  const complete = $derived(!!now?.ready && !again);
  const agentName = $derived(overview?.agents.find((a) => a.kind === (status?.running ? status.agent : agent))?.label ?? agent);
  const manual = $derived(now?.tools.some((p) => p.manual) ?? false);
  const size = $derived(now ? downloadSize(now.tools) : 0);
  const installing = $derived(status?.running ?? false);
  const signing = $derived(login?.running ?? false);

  $effect(() => {
    ready = now && complete;
    suggested = now?.agent?.kind ?? null;
  });

  async function look() {
    looking = true;
    try {
      overview = await toolbox.overview();
    } catch (err) {
      error = String(err);
    } finally {
      looking = false;
    }
  }

  // Beides läuft weiter, wenn man den Bereich verlässt.
  $effect(() => {
    let gone = false;
    let timer: ReturnType<typeof setTimeout>;
    async function follow() {
      const before = installing || signing;
      const [nextStatus, nextLogin] = await Promise.all([
        toolbox.status().catch(() => status),
        toolbox.loginStatus().catch(() => login),
      ]);
      if (gone) return;
      [status, login] = [nextStatus, nextLogin];
      if (before && !installing && !signing) {
        stopping = false;
        worked = true;
        if (login?.done) renewed = true;
        await look();
        onChanged?.();
      }
      if (!gone) timer = setTimeout(follow, installing || signing ? 500 : now?.ready ? 5000 : 1500);
    }
    look().then(follow);
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });

  async function act(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  const install = () =>
    act(async () => {
      await toolbox.install(agent, hooksConsent());
      status = await toolbox.status();
    });

  const signIn = () =>
    act(async () => {
      code = "";
      await toolbox.login(agent, usage && agent === "claude");
      login = await toolbox.loginStatus();
    });

  const cancelLogin = () =>
    act(async () => {
      await toolbox.stopLogin();
      login = null;
    });

  const sendCode = () =>
    act(async () => {
      await toolbox.code(code);
      code = "";
    });

  function stop() {
    stopping = true;
    toolbox.stop().catch((err) => (error = String(err)));
  }

  const recheck = () =>
    act(async () => {
      status = null;
      await look();
      onChanged?.();
    });

  const open = (page: Page) => toolbox.open(page).catch((err) => (error = String(err)));
</script>

{#snippet row(name: string, why: string, badge: { tone: string; text: string })}
  <li>
    <span class="what"><strong>{name}</strong> <span class="ui-muted small">{why}</span></span>
    <span class="ui-badge {badge.tone}">{badge.text}</span>
  </li>
{/snippet}

{#if now && (!complete || worked || installing)}
  <section class="ui-card start" aria-labelledby="{uid}-title">
    <div class="head">
      <h2 id="{uid}-title">{t(again || renewed ? "toolbox.againTitle" : "toolbox.title")}</h2>
      {#if !installing && !signing && !complete}
        <button type="button" class="ui-btn" onclick={recheck} disabled={busy || looking}>{t("toolbox.recheck")}</button>
      {/if}
    </div>

    {#if error}<p class="message ui-err" role="alert"><Pointed text={error} /></p>{/if}

    {#if complete && !installing}
      <p class="message ui-ok" role="status">{t("toolbox.ready")}</p>
    {:else}
      <p class="ui-muted">{t(again ? "toolbox.again" : now.login && now.tools.length === 0 ? "toolbox.almost" : "toolbox.intro")}</p>
      {#if !again}<ul>
        {#each overview?.parts ?? [] as part (part.tool)}
          {@render row(
            t(`toolbox.${part.tool}`),
            t(`toolbox.${part.tool}Why`),
            part.condition === "ready"
              ? { tone: "ui-ok", text: t("toolbox.there") }
              : { tone: "ui-warn", text: t(part.condition === "old" ? "toolbox.old" : "toolbox.missing") },
          )}
        {/each}
        {@render row(
          now.agent?.label ?? t("toolbox.agent"),
          t("toolbox.agentWhy"),
          now.agent ? { tone: "ui-ok", text: t("toolbox.there") } : { tone: "ui-warn", text: t("toolbox.missing") },
        )}
        {#if now.login || !now.agent}
          {@render row(
            t("toolbox.login"),
            t("toolbox.loginWhy"),
            now.login ? { tone: "ui-warn", text: t("toolbox.missing") } : { tone: "ui-neutral", text: t("toolbox.later") },
          )}
        {/if}
      </ul>{/if}

      {#if installing && status}
        <div class="block">
          <p role="status">
            {status.phase
              ? t(`toolbox.phase.${status.phase}`, { name: status.tool ? t(`toolbox.${status.tool}`) : agentName })
              : t("toolbox.installing")}
          </p>
          {#if status.total > 0}
            <progress max={status.total} value={status.done} aria-label={t("toolbox.installing")}></progress>
            <span class="ui-muted small">{t("toolbox.progress", { done: megabytes(status.done), total: megabytes(status.total) })}</span>
          {:else}
            <progress aria-label={t("toolbox.installing")}></progress>
          {/if}
          <p class="ui-muted small">{t("toolbox.background")}</p>
          {#if status.phase !== "setup"}
            <div>
              <button type="button" class="ui-btn" onclick={stop} disabled={stopping}>{t(stopping ? "toolbox.stopping" : "toolbox.stop")}</button>
            </div>
          {/if}
        </div>
      {:else}
        {#if status?.error}
          <p class="message ui-err" role="alert"><Pointed text={said(status.error)} /></p>
        {:else if status?.stopped}
          <p class="message ui-neutral" role="status">{t("toolbox.stopped")}</p>
        {/if}

        {#if now.tools.length > 0 || !now.agent}
          {#if !now.agent && !only}
            <fieldset disabled={busy}>
              <legend>{t("toolbox.choose")}</legend>
              {#each WAYS as w (w)}
                <label class="way" class:selected={way === w}>
                  <input type="radio" name="{uid}-way" value={w} bind:group={way} />
                  <span>
                    <strong>{t(`toolbox.way.${w}`)}</strong>
                    <span class="ui-muted small">{t(`toolbox.way.${w}Text`)}</span>
                  </span>
                </label>
              {/each}
            </fieldset>
          {/if}
          {#if manual}
            <p class="message ui-warn">{t("toolbox.manual")}</p>
          {:else}
            <div class="actions">
              <button type="button" class="ui-btn primary" onclick={install} disabled={busy}>{t("toolbox.install")}</button>
            </div>
            <p class="ui-muted small">
              {t(size === 0 ? "toolbox.sizeAgent" : now.agent ? "toolbox.sizeTools" : "toolbox.size", { size: megabytes(size) })}
            </p>
          {/if}
          <p class="small links">
            {t("toolbox.self")}
            {#each now.tools as part (part.tool)}
              <button type="button" class="link" onclick={() => open({ page: "tool", tool: part.tool })}>{t(`toolbox.${part.tool}`)}</button>
            {/each}
            {#if !now.agent}
              <button type="button" class="link" onclick={() => open({ page: "agent", agent })}>
                {overview?.agents.find((a) => a.kind === agent)?.label ?? agent}
              </button>
            {/if}
          </p>
        {:else if signing && login}
          <div class="block">
            <p role="status">{t("toolbox.waiting")}</p>
            {#if login.has_link}
              <div><button type="button" class="ui-btn" onclick={() => open({ page: "login" })}>{t("toolbox.openLink")}</button></div>
            {/if}
            {#if login.takes_code}
              <!-- Kein Formular: Die Karte steht auch mitten in einem. -->
              <div class="code">
                <label for="{uid}-code">{t("toolbox.code")}</label>
                <div class="actions">
                  <input
                    id="{uid}-code"
                    class="ui-input"
                    type="text"
                    autocomplete="off"
                    spellcheck="false"
                    bind:value={code}
                    onkeydown={(e) => {
                      if (e.key !== "Enter") return;
                      e.preventDefault();
                      if (code.trim() && !busy) sendCode();
                    }}
                  />
                  <button type="button" class="ui-btn" onclick={sendCode} disabled={busy || !code.trim()}>{t("toolbox.sendCode")}</button>
                </div>
              </div>
            {/if}
            <div><button type="button" class="link" onclick={cancelLogin} disabled={busy}>{t("toolbox.cancel")}</button></div>
          </div>
        {:else if now.login || again}
          {#if login?.error}<p class="message ui-err" role="alert"><Pointed text={said(login.error)} /></p>{/if}
          {#if way === "own" && agent === "codex"}
            <p>{t("toolbox.ownReady", { name: agentName })}</p>
            <div class="actions">
              <button type="button" class="ui-btn primary" onclick={onModels}>{t("toolbox.toModels")}</button>
              <button type="button" class="link" onclick={() => (way = "codex")}>{t("toolbox.signIn", { name: agentName })}</button>
            </div>
          {:else}
            <p class="ui-muted">{t("toolbox.signInText")}</p>
            {#if agent === "claude"}
              <label class="check"><input type="checkbox" bind:checked={usage} disabled={busy} /> {t("toolbox.usage")}</label>
            {/if}
            <div class="actions">
              <button type="button" class="ui-btn primary" onclick={signIn} disabled={busy}>{t("toolbox.signIn", { name: agentName })}</button>
              <button type="button" class="link" onclick={onModels}>{t("toolbox.models")}</button>
            </div>
          {/if}
        {/if}
      {/if}
    {/if}
  </section>
{:else if !overview && error}
  <p class="message ui-err" role="alert"><Pointed text={error} /></p>
{/if}

<style>
  .start { display: grid; gap: 14px; margin: 16px 0; text-align: left; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  h2 { margin: 0; font-size: 16px; }
  p { margin: 0; line-height: 1.5; }
  ul { list-style: none; margin: 0; padding: 0; display: grid; }
  li { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--border); }
  li:last-child { border-bottom: 0; }
  .small { font-size: 12.5px; line-height: 1.5; }
  .message { padding: 10px 14px; border-radius: 8px; }
  fieldset { border: 0; margin: 0; padding: 0; display: grid; gap: 8px; min-width: 0; }
  legend { font-weight: 500; padding: 0; margin-bottom: 8px; }
  .way { display: grid; grid-template-columns: auto 1fr; gap: 10px; align-items: start; padding: 12px 14px; border: 1px solid var(--border); border-radius: 10px; cursor: pointer; }
  .way.selected { border-color: var(--text); box-shadow: 0 0 0 1px var(--text); }
  .way input { margin: 4px 0 0; }
  .way span span { display: block; margin-top: 2px; }
  .block, .code { display: grid; gap: 10px; }
  .code label { font-weight: 500; }
  .code input { flex: 1; min-width: 0; }
  .actions, .links { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; }
  .check { display: flex; gap: 8px; align-items: center; }
  .link { font: inherit; font-size: 13px; background: none; border: 0; padding: 0; color: inherit; text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
  .link:disabled { opacity: 0.6; cursor: default; }
  progress { width: 100%; max-width: 520px; height: 8px; accent-color: var(--primary-bg); }
</style>
