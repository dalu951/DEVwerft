<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Das fertige Produkt online stellen (ADR-0044). Vorbereiten geschieht auf
  // dem Rechner, übertragen wird erst nach dem Okay im Dialog.
  import { untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { open } from "@tauri-apps/plugin-dialog";
  import Dialog from "#lib/components/Dialog.svelte";
  import BomSave from "#lib/components/care/BomSave.svelte";
  import EntriesCard from "#lib/components/publish/EntriesCard.svelte";
  import GapCard from "#lib/components/publish/GapCard.svelte";
  import UptimeCard from "#lib/components/publish/UptimeCard.svelte";
  import Qr from "#lib/components/publish/Qr.svelte";
  import DraftCard from "#lib/components/publish/DraftCard.svelte";
  import SharePreview from "#lib/components/publish/SharePreview.svelte";
  import TargetForm from "#lib/components/publish/TargetForm.svelte";
  import { i18n, t } from "#lib/i18n/index.svelte";
  import { formatStand } from "#lib/backup";
  import { ago } from "#lib/ideas";
  import { licenseHint } from "#lib/licenses";
  import {
    address,
    addressOpen,
    doubtText,
    draftable,
    exposureText,
    INVITE_COMMAND,
    offlineHere,
    outcomeText,
    progressText,
    publishApi,
    releaseLabel,
    repairWish,
    SERVER_COMMAND,
    setbackText,
    setbackWish,
    flawText,
    signUpText,
    sizeText,
    strangerClear,
    targetFits,
    targetName,
    type Begin,
    type Obstacle,
    type Outcome,
    type PublishState,
    type Review,
  } from "#lib/publish";

  let {
    path,
    savepoints,
    onWish,
  }: {
    path: string;
    savepoints: { commit: string; label: string; name?: string }[];
    /** Gibt einen Wunsch an den Weg weiter. `false`, wenn das nicht ging. */
    onWish: (text: string) => Promise<boolean>;
  } = $props();

  const SHOWN = 5;

  let view = $state<PublishState | null>(null);
  let choosing = $state(false);
  let review = $state<Review | null>(null);
  let toFolder = $state(false);
  let replace = $state(false);
  let noted = $state(false);
  let acceptOpen = $state(false);
  let repairing = $state(false);
  let looking = $state(false);
  let lookError = $state<string | null>(null);
  let obstacle = $state<Obstacle | null>(null);
  let done = $state<Outcome | null>(null);
  let stay = $state(false);
  let hidden = $state(false);
  /** Womit es auf dem Server beginnt. Hier gibt es keine Vorauswahl. */
  let begin = $state<Begin | null>(null);
  /** Der Entwurf wurde gerade gelöscht. */
  let gone = $state(false);
  let relative = $state(false);
  let mending = $state(false);
  let folder = $state<string | null>(null);
  /** Das erste Konto auf dem Server braucht einen Link. */
  let invited = $state(false);
  let invitation = $state<string | null>(null);
  let stopping = $state(false);
  let copied = $state(false);
  let phone = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const working = $derived(busy || !!view?.progress);
  const unplugged = $derived(view && offlineHere(view, view.offline));
  const licenseNote = $derived(review && licenseHint(review.licenses));
  /** Genau diese Fassung kam zuletzt aus dem Netz zurück. */
  const failed = $derived(review && view?.setback?.commit === review.commit ? view.setback : null);
  const asDraft = $derived(view && review && !toFolder ? draftable(view, review) : "no");
  const onServer = $derived(view?.target?.kind === "server");
  const reviewTitle = $derived(toFolder ? "publish.review.exportTitle" : review?.draft ? "publish.review.adopt" : "publish.review.title");
  const luggage = $derived(toFolder ? null : (review?.luggage ?? null));
  const blocked = $derived(!!review && ((!strangerClear(review.stranger) && !acceptOpen) || (!!luggage && !begin)));

  async function load() {
    try {
      view = await publishApi.get(path);
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    const project = path;
    untrack(load);
    // Mit einer geprüften Korrektur gibt es auch hier eine neue Fassung.
    const stops = ["publish-changed", "shield-changed"].map((name) =>
      listen<string>(name, (e) => {
        if (e.payload === project) load();
      }),
    );
    return () => stops.forEach((stop) => void stop.then((off) => off()).catch(() => {}));
  });

  function reset() {
    error = null;
    obstacle = null;
    done = null;
    folder = null;
    noted = false;
    replace = false;
    stay = false;
    gone = false;
    relative = false;
    mending = false;
    acceptOpen = false;
    repairing = false;
    lookError = null;
    invitation = null;
  }

  async function act(work: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await work();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      await load();
    }
  }

  /** Öffnet das Fenster vor dem Okay. */
  function present(next: Review) {
    hidden = view?.hidden ?? false;
    begin = null;
    review = next;
  }

  async function prepare(commit: string | null = null, asFolder = false) {
    reset();
    choosing = false;
    toFolder = asFolder;
    await act(async () => {
      const out = await publishApi.prepare(path, commit, asFolder);
      if (out.result === "ready") {
        present(out.review);
      } else obstacle = out.obstacle;
    });
  }

  function start() {
    reset();
    if (view && targetFits(view)) prepare();
    else choosing = true;
  }

  function chosen(next: PublishState) {
    const renewed = !!view?.releases.length;
    view = next;
    choosing = false;
    if (!renewed) prepare();
  }

  async function go() {
    const id = review?.id;
    // Beim ersten Mal fehlt auf dem Server noch das eigene Konto.
    invited = onServer && !view?.releases.length && review?.stranger.open_sign_up === false && (begin ?? "empty") === "empty";
    review = null;
    if (id !== undefined) await act(async () => void (done = await publishApi.go(path, id, replace, acceptOpen, stay, hidden, begin)));
  }

  /** Zeigt genau diesen Stand unter einem eigenen Link. */
  async function show() {
    const id = review?.id;
    review = null;
    if (id !== undefined) await act(async () => void (view = await publishApi.show(path, id, acceptOpen)));
  }

  /** Dieselben Dateien, die der Entwurf zeigt, und dasselbe Okay wie immer. */
  async function adopt() {
    reset();
    choosing = false;
    toFolder = false;
    await act(async () => present(await publishApi.adopt(path)));
  }

  async function withdraw() {
    reset();
    await act(async () => {
      view = await publishApi.withdraw(path);
      gone = true;
    });
  }

  async function saveFolder() {
    const id = review?.id;
    const invite = review?.stranger.open_sign_up === false;
    const into = await open({ directory: true });
    if (id === undefined || typeof into !== "string") return;
    await act(async () => {
      folder = await publishApi.export(path, id, into, acceptOpen, hidden);
      invited = invite;
      dismiss();
    });
  }

  function dismiss() {
    review = null;
    publishApi.discard(path).catch(() => {});
  }

  async function wish(text: string) {
    if (await onWish(text)) noted = true;
  }

  /** Fragt die eigene Datenbank im Netz, wie es ein Fremder könnte. */
  async function look() {
    if (!review) return;
    looking = true;
    lookError = null;
    try {
      const next = await publishApi.look(path, review.id);
      if (review) review = next;
      acceptOpen = false;
    } catch (err) {
      lookError = String(err);
    } finally {
      looking = false;
    }
  }

  async function takeOffline() {
    stopping = false;
    reset();
    await act(async () => void (view = await publishApi.offline(path)));
  }

  /** Zeigt oder verbirgt den Code, mit dem das Produkt aufs Handy kommt. */
  async function togglePhone() {
    if (phone) phone = null;
    else await act(async () => void (phone = await publishApi.qr(path)));
  }

  /** Holt den Link für ein neues Konto vom Server. */
  const invite = () => act(async () => void (invitation = await publishApi.inviteServer(path)));

  async function copy(text = view?.url) {
    if (!text) return;
    await navigator.clipboard.writeText(text).catch((err) => (error = String(err)));
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }
</script>

{#if view}
  <section class="ui-card" aria-labelledby="publish-title">
    <div class="head">
      <h2 id="publish-title">{t("publish.title")}</h2>
      {#if view.releases.length}
        <span class="ui-badge {view.online ? 'ui-ok' : 'ui-neutral'}">{t(view.online ? "publish.online" : "publish.offline")}</span>
      {/if}
    </div>

    {#if view.online && view.url}
      <div class="live">
        <span class="url">{address(view)}</span>
        <button class="ui-btn" onclick={() => copy()}>{t(copied ? "publish.copied" : "publish.copy")}</button>
        <button class="ui-btn" class:primary={!view.newer} onclick={() => act(() => publishApi.open(path))}>{t("publish.visit")}</button>
        <button class="ui-btn" onclick={togglePhone} aria-expanded={phone !== null} disabled={working}>{t("share.install")}</button>
      </div>
      {#if phone}
        <Qr svg={phone} label={t("share.install.qr")}>
          <p>{t("share.install.scan")}</p>
          <ul>
            <li>{t("share.install.iphone")}</li>
            <li>{t("share.install.android")}</li>
          </ul>
          {#if unplugged}<p>{t(`publish.offline.${unplugged}`)}</p>{/if}
          {#if view.url.startsWith("http://")}<p class="ui-muted small">{t("share.install.http")}</p>
          {:else if !view.app}<p class="ui-muted small">{t("share.install.old")}</p>{/if}
        </Qr>
      {/if}
      <p class="ui-muted">{view.newer ? t("publish.newer", { time: ago(view.releases[0].at) }) : t("publish.current")}</p>
    {:else if !choosing && obstacle?.reason !== "needs-login"}
      <p class="ui-muted">{t(view.releases.length ? "publish.wasOnline" : view.server ? "publish.server.intro" : "publish.intro")}</p>
    {/if}

    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    {#if view.setback && !view.progress}
      <div class="notice warn" role="status">
        <p>{setbackText(view.setback)}</p>
        {#if mending}<p>{t("publish.setback.noted")}</p>
        {:else}<button class="ui-btn" onclick={async () => (mending = await onWish(setbackWish(view!.setback!)))}>{t("publish.setback.repair")}</button>{/if}
      </div>
    {:else if done && done.result !== "setback"}
      <div class="notice {done.result === 'fine' ? 'good' : 'warn'}" role="status">
        <p>{outcomeText(done)}</p>
        {#if invited && !invitation}
          <p>{t("publish.server.invite.first")}</p>
          <button class="ui-btn" onclick={invite} disabled={working}>{t("publish.server.invite")}</button>
        {/if}
      </div>
    {/if}
    {#if invitation}
      <div class="notice" role="status">
        <p>{t("publish.server.invite.hint")}</p>
        <code class="command">{invitation}</code>
        <button class="ui-btn" onclick={() => copy(invitation!)}>{t(copied ? "publish.copied" : "publish.draft.copy")}</button>
      </div>
    {/if}
    {#if gone && !view.draft}<div class="notice good" role="status">{t("publish.draft.gone")}</div>{/if}
    {#if view.draft && !choosing && !view.progress}
      {#key view.draft.url}
        <DraftCard {path} {view} draft={view.draft} busy={working} {onWish} {act} onAdopt={adopt} onDiscard={withdraw} />
      {/key}
    {/if}
    {#if folder}
      <div class="notice good" role="status">
        <p>{t("publish.done.folder", { path: folder })}</p>
        {#if view.server}
          <p>{t("publish.done.server")}</p>
          <code class="command">{SERVER_COMMAND}</code>
          {#if invited}
            <p>{t("publish.done.invite")}</p>
            <code class="command">{INVITE_COMMAND}</code>
          {/if}
        {/if}
      </div>
    {/if}
    {#if obstacle}
      <div class="notice warn" role="alert">
        <p>{t(`publish.blocked.${obstacle.reason}`)}</p>
        {#if obstacle.reason === "secrets"}
          <ul>{#each obstacle.files as file (file)}<li><code>{file}</code></li>{/each}</ul>
        {:else if obstacle.reason === "build"}
          <details><summary>{t("publish.why")}</summary><pre>{obstacle.output}</pre></details>
        {:else if obstacle.reason === "needs-server" || obstacle.reason === "needs-login"}
          {@const login = obstacle.reason === "needs-login"}
          {#if noted}<p>{t("publish.blocked.rebuildNoted")}</p>
          {:else}<button class="ui-btn" onclick={() => wish(t(login ? "publish.wish.login" : "publish.wish.server"))}>{t(login ? "publish.blocked.login" : "publish.blocked.rebuild")}</button>{/if}
        {/if}
      </div>
    {/if}

    {#if view.progress}
      <div class="progress" aria-live="polite">
        <span class="pulse" aria-hidden="true"></span>
        <span class="grow">{progressText(view.progress)}</span>
        {#if view.progress.step === "preparing"}
          <button class="ui-btn" onclick={() => publishApi.cancel(path)}>{t("publish.stop")}</button>
        {:else if view.progress.step === "checking-new" || view.progress.step === "checking-draft"}
          <button class="ui-btn" onclick={() => publishApi.cancel(path)}>{t("publish.now.stop")}</button>
        {/if}
      </div>
    {:else if choosing}
      <TargetForm {path} state={view} onChosen={chosen} onFolder={() => prepare(null, true)} onClose={() => (choosing = false)} />
    {:else if !view.online || view.newer}
      <div class="actions">
        <button class="ui-btn" class:primary={!view.draft} onclick={start} disabled={working}>
          {t(view.online ? "publish.update" : view.releases.length ? "publish.again" : "publish.start")}
        </button>
        <span class="ui-muted small">{t("publish.promise")}</span>
      </div>
    {/if}

    {#if onServer && view.releases.length && !choosing}
      <EntriesCard {path} {view} busy={working} onChange={(next) => (view = next)} />
    {/if}
    {#if !choosing}
      <GapCard {path} onPublish={start} onExport={() => prepare(null, true)} busy={working} />
      <UptimeCard
        {path}
        ask={view.server && !onServer}
        onRepublish={view.online && view.releases.length ? () => prepare(view!.releases[0].commit) : null}
        onPublish={view.server && !onServer ? () => prepare(null, true) : start}
        busy={working}
      />
    {/if}

    {#if (view.releases.length || view.server) && !choosing}
      <details>
        <summary>{t("bom.title")}</summary>
        <div class="bom"><BomSave {path} commit={view.releases[0]?.commit ?? null} /></div>
      </details>
    {/if}

    {#if view.target && !choosing}
      <details>
        <summary>{t("publish.more")}</summary>
        {#if view.releases.length}
          <h3>{t("publish.versions")}</h3>
          <p class="ui-muted small">{t("publish.versionsHint")}</p>
          <ul class="versions">
            {#each view.releases as release, i (release.commit)}
              <li>
                <span class="grow">{releaseLabel(release.commit, savepoints)} <span class="ui-muted small">{ago(release.at)}</span></span>
                {#if i === 0}
                  <span class="ui-badge {view.online ? 'ui-ok' : 'ui-neutral'}">{t(view.online ? "publish.version.now" : "publish.version.last")}</span>
                {:else}
                  <button class="ui-btn" onclick={() => prepare(release.commit)} disabled={working}>{t("publish.version.back")}</button>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if view.online && view.releases.length}
          <p class="search ui-muted small">
            {t(view.hidden ? "publish.hidden.on" : "publish.hidden.off")}
            <button class="ui-btn" onclick={() => prepare(view!.releases[0].commit)} disabled={working}>{t("publish.hidden.change")}</button>
          </p>
        {/if}
        <p class="ui-muted small">
          {t("publish.target")}: {targetName(view.target)}
          {#if onServer && view.online}<br />{t("publish.server.resendHint")}{/if}
        </p>
        <div class="actions">
          <button class="ui-btn" onclick={() => { reset(); choosing = true; }} disabled={working}>{t("publish.reconnect")}</button>
          <button class="ui-btn" onclick={() => prepare(null, true)} disabled={working}>{t("publish.export")}</button>
          {#if onServer && view.online}
            <button class="ui-btn" onclick={invite} disabled={working}>{t("publish.server.invite")}</button>
            <button class="ui-btn" onclick={() => prepare(view!.releases[0].commit)} disabled={working}>{t("publish.server.resend")}</button>
          {/if}
          {#if view.online}
            <button class="ui-btn" onclick={() => (stopping = true)} disabled={working}>{t("publish.takeOffline")}</button>
          {:else}
            <button class="ui-btn" onclick={() => act(async () => { view = await publishApi.forget(path); choosing = true; })} disabled={working}>{t("publish.forget")}</button>
          {/if}
        </div>
      </details>
    {/if}
  </section>

  <Dialog open={review !== null} label={t(reviewTitle)} onClose={dismiss}>
    {#if review}
      <h2>{t(reviewTitle)}</h2>
      <dl>
        {#if !toFolder}
          <dt>{t("publish.review.where")}</dt>
          <dd><strong>{addressOpen(view) ? t("publish.review.whereOpen", { address: address(view) }) : address(view)}</strong></dd>
        {/if}
        <dt>{t("publish.review.what")}</dt>
        <dd>{t("publish.review.files", { count: review.files, size: sizeText(review.bytes, i18n.locale) })}</dd>
      </dl>
      <p>✓ {t(review.draft ? "publish.review.same" : "publish.review.built")}</p>
      {#if !toFolder}
        {@const offline = offlineHere(view, review.offline)}
        {#if offline === "full"}<p>✓ {t("publish.offline.full")}</p>
        {:else if offline}<p class="ui-muted small">{t("publish.offline.partly")}</p>{/if}
      {/if}
      <SharePreview {path} {review} address={address(view)} netlify={view.target?.kind === "netlify"} folder={toFolder} {onWish} bind:hidden />
      {#if !strangerClear(review.stranger)}
        <div class="notice warn">
          <p><strong>{t(review.stranger.exposures.length ? "publish.stranger.open" : "publish.stranger.unsure")}</strong></p>
          <ul>
            {#each review.stranger.exposures.slice(0, SHOWN) as e (e.place + e.name)}<li>{exposureText(e)}</li>{/each}
            {#if review.stranger.exposures.length > SHOWN}<li>{t("publish.review.more", { count: review.stranger.exposures.length - SHOWN })}</li>{/if}
            {#each review.stranger.doubts.slice(0, SHOWN) as d (JSON.stringify(d))}<li>{doubtText(d)}</li>{/each}
            {#if review.stranger.doubts.length > SHOWN}<li>{t("publish.review.more", { count: review.stranger.doubts.length - SHOWN })}</li>{/if}
          </ul>
          {#if repairing}<p>{t("publish.review.noted")}</p>
          {:else}<button class="ui-btn" onclick={async () => (repairing = await onWish(repairWish(review!.stranger)))}>{t("publish.stranger.repair")}</button>{/if}
          <label class="check"><input type="checkbox" bind:checked={acceptOpen} /> {t("publish.stranger.accept")}</label>
        </div>
      {:else if review.stranger.shared}
        <p>✓ {t(review.stranger.visited && !review.stranger.remote ? "publish.stranger.safeVisited" : "publish.stranger.safeRead")}</p>
      {/if}
      {#if review.stranger.grouped}<p>✓ {t("publish.stranger.grouped")}</p>{/if}
      {#if review.stranger.no_second_user}<p class="ui-muted small">{t("publish.stranger.noSecond")}</p>{/if}
      {#if review.stranger.remote}
        <div class="look">
          <p class="ui-muted small">{t("publish.stranger.lookHint", { host: review.stranger.remote })}</p>
          <button class="ui-btn" onclick={look} disabled={looking}>{t(looking ? "publish.checking" : "publish.stranger.look")}</button>
          {#if lookError}<p class="small" role="alert"><Pointed text={lookError} /></p>{/if}
        </div>
      {/if}
      {#if review.server}
        <p>{t(toFolder ? "publish.review.ownServer" : view.releases.length ? "publish.review.onServerAgain" : luggage ? "publish.review.onServerChoice" : "publish.review.onServer")} {signUpText(review.stranger)}</p>
      {/if}
      {#if luggage}
        <fieldset>
          <legend>{t("publish.begin.title")}</legend>
          {#if luggage.copy}
            <label class="option"><input type="radio" bind:group={begin} value="copy" /> <span>{t("publish.begin.copy", { time: formatStand(luggage.copy.at) })}<small>{t("publish.begin.copyHint")}</small></span></label>
          {/if}
          {#if luggage.mine}
            <label class="option"><input type="radio" bind:group={begin} value="mine" /> <span>{t("publish.begin.mine", { count: luggage.mine })}<small>{t("publish.begin.mineHint")}</small></span></label>
          {/if}
          <label class="option"><input type="radio" bind:group={begin} value="empty" /> <span>{t("publish.begin.empty")}<small>{t("publish.begin.emptyHint")}</small></span></label>
        </fieldset>
      {/if}
      {#if review.needs_server}<div class="notice warn">{t("publish.review.server")}</div>{/if}
      {#if review.no_legal}
        <div class="notice warn">
          <p>{t("publish.review.legal")}</p>
          {#if noted}<p>{t("publish.review.noted")}</p>
          {:else}<button class="ui-btn" onclick={() => wish(t("publish.wish.legal"))}>{t("publish.review.legalAdd")}</button>{/if}
        </div>
      {/if}
      {#if licenseNote}<p class="ui-muted small">{licenseNote} <Pointed text={t("license.publishHint")} /></p>{/if}
      {#if !toFolder && review.conflicts.length}
        <div class="notice warn">
          <p>{t("publish.review.conflicts", { count: review.conflicts.length })}</p>
          <ul>
            {#each review.conflicts.slice(0, SHOWN) as file (file)}<li><code>{file}</code></li>{/each}
            {#if review.conflicts.length > SHOWN}<li>{t("publish.review.more", { count: review.conflicts.length - SHOWN })}</li>{/if}
          </ul>
          <label class="check"><input type="checkbox" bind:checked={replace} /> {t("publish.review.replace")}</label>
        </div>
      {/if}
      {#if !toFolder && failed}
        <div class="notice warn">
          <p>{t("publish.setback.before", { why: flawText(failed) })}</p>
          <label class="check"><input type="checkbox" bind:checked={stay} /> {t("publish.setback.stay")}</label>
        </div>
      {/if}
      {#if !toFolder}
        <p>{t("publish.review.public")}</p>
        {#if view.target?.kind === "netlify"}<p class="ui-muted small">{t("publish.review.credits")}</p>{/if}
      {/if}
      {#if asDraft === "yes"}
        <p class="ui-muted small">{t("publish.draft.makeHint")} {t("publish.draft.secret")} {view.draft ? t("publish.draft.replaces") : ""}</p>
      {:else if asDraft === "rooted"}
        <div class="look">
          <p class="ui-muted small">{t("publish.draft.rooted")}</p>
          {#if relative}<p class="small">{t("publish.review.noted")}</p>
          {:else}<button class="ui-btn" onclick={async () => (relative = await onWish(t("publish.wish.relative")))}>{t("publish.draft.rootedFix")}</button>{/if}
        </div>
      {/if}
      <div class="actions">
        {#if toFolder}
          <button class="ui-btn primary" onclick={saveFolder} disabled={busy || looking || blocked}>{t("publish.review.export")}</button>
        {:else}
          <button class="ui-btn primary" onclick={go} disabled={busy || looking || blocked || (review.conflicts.length > 0 && !replace)}>{t("publish.review.go")}</button>
          {#if asDraft === "yes"}<button class="ui-btn" onclick={show} disabled={busy || looking || blocked}>{t("publish.draft.make")}</button>{/if}
        {/if}
        <button class="ui-btn" onclick={dismiss}>{t(toFolder ? "publish.cancel" : "publish.review.cancel")}</button>
      </div>
    {/if}
  </Dialog>

  <Dialog open={stopping} label={t("publish.takeOfflineAsk")} onClose={() => (stopping = false)}>
    <h2>{t("publish.takeOfflineAsk")}</h2>
    <p>{t(onServer ? "publish.takeOfflineServer" : view.target?.kind === "webspace" ? "publish.takeOfflineWebspace" : "publish.takeOfflineNetlify")}</p>
    {#if view.draft}<p>{t("publish.takeOfflineDraft")}</p>{/if}
    {#if unplugged}<p>{t("publish.takeOfflineKept")}</p>{/if}
    <div class="actions">
      <button class="ui-btn danger" onclick={takeOffline}>{t("publish.takeOffline")}</button>
      <button class="ui-btn" onclick={() => (stopping = false)}>{t("publish.cancel")}</button>
    </div>
  </Dialog>
{/if}

<style>
  section { display: flex; flex-direction: column; gap: 12px; }
  .head { display: flex; align-items: center; gap: 10px; }
  h2 { font-size: 15px; margin: 0; }
  h3 { font-size: 14px; margin: 16px 0 4px; }
  p { margin: 0; line-height: 1.55; }
  .live { display: flex; align-items: center; gap: 10px; }
  .url { flex: 1; min-width: 0; font-size: 17px; font-weight: 600; overflow-wrap: anywhere; user-select: text; }
  .actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-top: 4px; }
  .small { font-size: 12px; }
  .grow { flex: 1; min-width: 0; }
  .progress { display: flex; align-items: center; gap: 14px; }
  .pulse { width: 12px; height: 12px; border-radius: 50%; background: var(--accent); animation: pulse 1.6s infinite; }
  @keyframes pulse { 50% { opacity: 0.25; } }
  .notice { margin: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 8px; line-height: 1.5; overflow-wrap: anywhere; }
  .good { background: var(--ok-bg); color: var(--ok-fg); }
  .warn { background: var(--warn-bg); color: var(--warn-fg); }
  .notice ul { margin: 0; padding-left: 18px; }
  .notice details { width: 100%; }
  pre { white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12px; max-height: 220px; overflow: auto; margin: 8px 0 0; }
  .bom { margin-top: 10px; }
  summary { cursor: pointer; font-weight: 500; }
  .command { user-select: text; }
  .versions { list-style: none; margin: 0 0 10px; padding: 0; }
  .versions li { display: flex; align-items: center; gap: 12px; padding: 6px 0; }
  .search { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; margin-bottom: 8px; }
  .check { display: flex; gap: 8px; align-items: center; font-weight: 500; }
  fieldset { border: 1px solid var(--border); border-radius: 8px; margin: 12px 0 0; padding: 10px 14px; display: flex; flex-direction: column; gap: 10px; }
  legend { font-weight: 600; padding: 0 4px; }
  .option { display: flex; gap: 8px; align-items: flex-start; }
  .option small { display: block; color: var(--text-muted); font-size: 12px; line-height: 1.5; margin-top: 2px; }
  .look { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; margin-top: 12px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 6px 16px; margin: 14px 0; }
  dt { color: var(--text-muted); }
  dd { margin: 0; overflow-wrap: anywhere; }
  :global(.dialog-panel) h2 { font-size: 17px; }
  :global(.dialog-panel) > p, :global(.dialog-panel) .notice { margin-top: 12px; }
  :global(.dialog-panel) > .actions { margin-top: 18px; }
</style>
