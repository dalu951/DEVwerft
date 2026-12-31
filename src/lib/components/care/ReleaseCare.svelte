<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  import MarkdownPreview from "#lib/components/files/MarkdownPreview.svelte";
  import { t, said } from "#lib/i18n/index.svelte";
  import { autopilot, type OwnVersion } from "#lib/autopilot";
  import { bumpLabel, groupLabel, releases, type ChangeGroup, type ReleaseView } from "#lib/care";

  let { repo }: { repo: string } = $props();

  let view = $state<ReleaseView | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);

  let own = $state<OwnVersion | null>(null);

  const plan = $derived(view?.plan ?? null);
  // Vom Autopiloten vorbereitet, aber noch nicht in diesem Ordner angekommen.
  const proposal = $derived(own && !plan?.prepared && view?.latest !== own.tag ? own : null);
  // Einen fertigen Text zeigen, wie er im Projekt steht. Die erste Zeile ist nur die Überschrift.
  const written = $derived(
    plan && !plan.files.includes("CHANGELOG.md") ? plan.notes.split("\n").slice(1).join("\n").trim() : "",
  );
  const groups = $derived.by(() => {
    const map = new Map<ChangeGroup, NonNullable<typeof plan>["entries"]>();
    for (const entry of plan?.entries ?? []) {
      map.set(entry.group, [...(map.get(entry.group) ?? []), entry]);
    }
    return [...map.entries()];
  });

  async function run(action: () => Promise<void>) {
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

  async function load() {
    const [plan, status] = await Promise.all([
      releases.plan(repo),
      // Ohne Autopilot geht hier alles wie gewohnt.
      autopilot.status(repo).catch(() => null),
    ]);
    view = plan;
    own = status?.version ?? null;
  }

  function create() {
    if (!plan) return;
    const { tag, files } = plan;
    run(async () => {
      const outcome = await releases.create(repo, tag);
      notice = t(files.length ? "release.created" : "release.tagged", { tag: outcome.tag });
      await load();
    });
  }

  function publish() {
    run(async () => {
      const outcome = await releases.publish(repo);
      notice = outcome.release_url
        ? t("release.published", { tag: outcome.tag, url: outcome.release_url })
        : `${t("release.pushed", { tag: outcome.tag, branch: outcome.branch })} ${outcome.note ?? ""}`;
    });
  }

  run(load);
</script>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

{#if proposal}
  <section class="card publish">
    <div>
      <strong>{t(proposal.landed ? "release.landed" : "release.proposed", { tag: proposal.tag })}</strong>
      <p class="muted"><Pointed text={t(proposal.landed ? "release.landedText" : "release.proposedText")} /></p>
    </div>
    <a class="secondary" href={proposal.url} target="_blank" rel="noreferrer">{t("release.proposedOpen")}</a>
  </section>
{/if}

<!-- Auch neben neueren Änderungen, sonst käme eine eben angelegte Version nie hinaus. -->
{#if view?.latest && !plan?.prepared}
  <section class="card publish">
    <div>
      <strong>{t("release.publishTitle", { tag: view.latest })}</strong>
      <p class="muted">{t("release.publishText")}</p>
    </div>
    <button class="secondary" onclick={publish} disabled={busy}>{t("release.publish")}</button>
  </section>
{/if}

{#if view && !plan}
  <section class="card empty">
    <p><strong>{t("release.noneNeeded")}</strong></p>
    <p class="muted">{view.message ? said(view.message) : ""}</p>
    <button class="secondary" onclick={() => run(load)} disabled={busy}>{t("care.recheck")}</button>
  </section>
{:else if plan}
  <section class="card summary">
    <div>
      <div class="muted small">{t("release.next")}</div>
      <div class="version">{plan.tag}</div>
      <p class="muted">
        {#if plan.prepared}
          {t("release.prepared")}
          {#if plan.prepared.later}{t("release.later", { count: plan.prepared.later })}{/if}
        {:else if plan.previous && plan.bump}
          {t(`release.since.${plan.bump}`, { previous: plan.previous, reason: bumpLabel[plan.bump] })}
        {:else}
          {t("release.first")}
        {/if}
      </p>
    </div>
    <div class="actions">
      <button class="secondary" onclick={() => run(load)} disabled={busy}>{t("care.recheck")}</button>
      <button class={proposal ? "secondary" : "primary"} onclick={create} disabled={busy || proposal?.landed}>{t("release.create", { tag: plan.tag })}</button>
    </div>
  </section>

  <div class="split-release">
    <section>
      <h2>{t("release.changes")}</h2>
      <div class="card notes">
        {#if written}
          <MarkdownPreview text={written} />
        {:else}
        {#each groups as [group, entries]}
          <h3>{groupLabel[group]}</h3>
          <ul>
            {#each entries as e (e.commit + e.text)}
              <li>{#if e.scope}<strong>{e.scope}:</strong> {/if}{e.text} <span class="sha">{e.commit}</span></li>
            {/each}
          </ul>
        {:else}
          <p class="muted">{t("release.maintenance")}</p>
        {/each}
        {/if}
      </div>
    </section>
    <section>
      <h2>{t("release.files")}</h2>
      <div class="card">
        <ul class="files-list">
          {#each plan.files as file}<li class="mono">{file}</li>{/each}
        </ul>
        <p class="muted small">
          {t(plan.files.length ? "release.after" : "release.nothingToChange", { tag: plan.tag })}
        </p>
      </div>
    </section>
  </div>
{/if}

<style>
  .publish { display: flex; justify-content: space-between; align-items: center; gap: 24px; margin-bottom: 16px; padding: 14px 20px; }
  .publish p { margin: 2px 0 0; }
  .publish button { white-space: nowrap; }
  .summary { display: flex; justify-content: space-between; align-items: center; gap: 24px; }
  .summary p { margin: 4px 0 0; }
  .version { font-size: 28px; font-weight: 600; letter-spacing: -0.01em; margin: 2px 0; }
  .actions { display: flex; gap: 8px; }
  .actions button { white-space: nowrap; }
  .small { font-size: 12px; }
  .split-release { display: grid; grid-template-columns: 1fr 300px; gap: 16px; align-items: start; }
  .notes h3 { font-size: 13px; margin: 16px 0 6px; }
  .notes h3:first-child { margin-top: 0; }
  .notes ul, .files-list { margin: 0; padding-left: 18px; }
  .notes li { margin: 4px 0; }
  a.secondary { white-space: nowrap; text-decoration: none; }
  .files-list { list-style: none; padding: 0; }
  .files-list li { padding: 3px 0; }
  .sha { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--text-muted); }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
</style>
