<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Laufende und beendete Umstellungen eines Projekts (ADR-0091).
  import { onDestroy, untrack } from "svelte";
  import Dialog from "#lib/components/Dialog.svelte";
  import { sync } from "#lib/git";
  import { said, t } from "#lib/i18n/index.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import { jumpText, upgradeApi, type Upgrade } from "#lib/upgrade.svelte";
  import UpgradeCard from "./UpgradeCard.svelte";

  let { project, version = 0, onRunning }: { project: string; /** Ändert sich, wenn neu nachgesehen werden soll. */ version?: number; onRunning?: (running: boolean) => void } = $props();

  let list = $state<Upgrade[]>([]);
  let stopping = $state<number[]>([]);
  let busy = $state<number | null>(null);
  let discarding = $state<Upgrade | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let hasRemote = $state(true);

  async function refresh() {
    try {
      list = await upgradeApi.list(project);
      stopping = stopping.filter((id) => list.some((u) => u.id === id && !u.state.ending));
      onRunning?.(list.some((u) => !u.state.ending));
      const ended = list.find((u) => u.state.ending);
      inbox.show(ended ? { place: "upgrade", project, record: String(ended.id) } : null);
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    void version;
    const path = project;
    untrack(refresh);
    sync
      .remotes(path)
      .then((all) => (hasRemote = all.some((r) => r.name === "origin")))
      .catch(() => {});
    const stop = upgradeApi.onChanged(path, () => void refresh());
    return () => void stop.then((off) => off()).catch(() => {});
  });
  onDestroy(() => inbox.show(null));

  function stop(id: number) {
    stopping = [...stopping, id];
    upgradeApi.stop(id).catch((err) => (error = String(err)));
  }

  async function act(id: number, action: () => Promise<void>) {
    busy = id;
    error = null;
    notice = null;
    try {
      await action();
    } catch (err) {
      error = String(err);
    } finally {
      busy = null;
      await refresh();
    }
  }

  const publish = (id: number) =>
    act(id, async () => {
      const report = await upgradeApi.publish(id);
      notice = said(report.note);
    });

  function discard(upgrade: Upgrade) {
    // Ohne Arbeitskopie geht nichts verloren.
    if (upgrade.copy && discarding !== upgrade) {
      discarding = upgrade;
      return;
    }
    discarding = null;
    void act(upgrade.id, () => upgradeApi.discard(upgrade.id));
  }
</script>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}
{#if list.length}
  <section class="upgrades" aria-label={t("upgrade.list")}>
    <h2>{t("upgrade.list")}</h2>
    {#each list as upgrade (upgrade.id)}
      <UpgradeCard
        {upgrade}
        {hasRemote}
        stopping={stopping.includes(upgrade.id)}
        busy={busy === upgrade.id}
        onStop={() => stop(upgrade.id)}
        onResume={() => act(upgrade.id, () => upgradeApi.resume(project, upgrade.id))}
        onPublish={() => publish(upgrade.id)}
        onDiscard={() => discard(upgrade)}
      />
    {/each}
  </section>
{/if}

{#if discarding}
  {@const upgrade = discarding}
  <Dialog open label={t("upgrade.discardTitle")} onClose={() => (discarding = null)}>
    <h2>{t("upgrade.discardTitle")}</h2>
    <p>{t("upgrade.discardText", { jump: jumpText(upgrade.jump) })}</p>
    <div class="buttons">
      <button class="secondary" onclick={() => (discarding = null)}>{t("upgrade.cancel")}</button>
      <button class="danger" onclick={() => discard(upgrade)}>{t("upgrade.discard")}</button>
    </div>
  </Dialog>
{/if}

<style>
  .upgrades { display: grid; gap: 12px; margin-bottom: 16px; }
  .upgrades h2 { margin: 0; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
</style>
