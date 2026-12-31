<script lang="ts">
  // Schutz der Sicherung mit einem Passwort: einschalten, ändern, ausschalten
  // und auf einem anderen Rechner wieder öffnen (ADR-0132).
  import Dialog from "#lib/components/Dialog.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import PasswordForm from "#lib/components/backup/PasswordForm.svelte";
  import { backup, type BackupOverview } from "#lib/backup";
  import { said, t } from "#lib/i18n/index.svelte";

  let { data, onChanged }: { data: BackupOverview; onChanged: () => void } = $props();

  type Step = "protect" | "change" | "stop" | "unlock";
  const titles = {
    protect: "backup.lock.protectTitle",
    change: "backup.lock.changeTitle",
    stop: "backup.lock.stopTitle",
    unlock: "backup.lock.unlockTitle",
  } as const;

  let step = $state<Step | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let password = $state("");

  function open(next: Step) {
    step = next;
    error = null;
    notice = null;
    password = "";
  }

  async function attempt(work: () => Promise<string | null>) {
    busy = true;
    error = null;
    notice = null;
    try {
      notice = await work();
      step = null;
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
      password = "";
      onChanged();
    }
  }

  const leftOpen = (names: string[]) => t("backup.lock.failed", { names: names.map((name) => said(name)).join(", ") });

  const protect = (chosen: string) =>
    attempt(async () => {
      const failed = await backup.protect(chosen);
      return [t("backup.lock.done"), failed.length ? leftOpen(failed) : ""].filter(Boolean).join(" ");
    });

  const change = (chosen: string) =>
    attempt(async () => {
      await backup.changePassword(chosen);
      return t("backup.lock.changed");
    });

  const seal = () =>
    attempt(async () => {
      const failed = await backup.seal();
      return failed.length ? leftOpen(failed) : null;
    });

  function unlock(event: SubmitEvent) {
    event.preventDefault();
    attempt(async () => {
      await backup.unlock(password);
      return null;
    });
  }

  function stop() {
    attempt(async () => {
      await backup.unprotect();
      return null;
    });
  }
</script>

<div class="lock">
  <div class="row">
    <span class="grow">
      <strong>{t("backup.lock.title")}</strong>
      <span class="small" class:ui-muted={!data.key_missing} class:warn={data.key_missing}>
        {t(data.key_missing ? "backup.lock.missing" : data.protected ? "backup.lock.on" : "backup.lock.off")}
      </span>
    </span>
    {#if data.sealing}
      <span class="ui-badge ui-neutral" role="status">{t("backup.lock.working")}</span>
    {:else if data.key_missing}
      <button class="ui-btn primary" onclick={() => open("unlock")}>{t("backup.lock.enter")}</button>
    {:else if data.protected}
      <button class="ui-btn" disabled={busy} onclick={() => open("change")}>{t("backup.lock.change")}</button>
      <button class="ui-btn" disabled={busy} onclick={() => open("stop")}>{t("backup.lock.stop")}</button>
    {:else}
      <button class="ui-btn" disabled={busy} onclick={() => open("protect")}>{t("backup.lock.protect")}</button>
    {/if}
  </div>
  {#if data.locked && !data.key_missing}
    <div class="row">
      <span class="grow small warn">{t("backup.lock.locked", { count: data.locked })}</span>
      <button class="ui-btn" onclick={() => open("unlock")}>{t("backup.lock.enter")}</button>
    </div>
  {/if}
  {#if data.unsealed && !data.sealing && !data.key_missing}
    <div class="row">
      <span class="grow small warn">{t("backup.lock.unsealed", { count: data.unsealed })}</span>
      <button class="ui-btn" disabled={busy} onclick={seal}>{t("backup.lock.seal")}</button>
    </div>
  {/if}
  {#if notice}<p class="small line" role="status">{notice}</p>{/if}
  {#if error && !step}<p class="small line error" role="alert"><Pointed text={error} /></p>{/if}
</div>

<Dialog open={!!step} label={step ? t(titles[step]) : ""} onClose={() => !busy && (step = null)}>
  {#if step}
    <h2>{t(titles[step])}</h2>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    {#snippet cancel()}
      <button class="ui-btn" type="button" disabled={busy} onclick={() => (step = null)}>{t("common.cancel")}</button>
    {/snippet}
    {#if step === "protect"}
      <p>{t("backup.lock.protectText")}</p>
      <PasswordForm {busy} label={t("backup.lock.go")} onSubmit={protect}>{@render cancel()}</PasswordForm>
    {:else if step === "change"}
      <p>{t("backup.lock.changeText")}</p>
      <PasswordForm {busy} label={t("backup.lock.changeGo")} onSubmit={change}>{@render cancel()}</PasswordForm>
    {:else if step === "stop"}
      <p>{t("backup.lock.stopText")}</p>
      <div class="buttons">
        {@render cancel()}
        <button class="ui-btn danger" disabled={busy} onclick={stop}>{t("backup.lock.stopGo")}</button>
      </div>
    {:else}
      <form onsubmit={unlock}>
        <p>{t("backup.lock.unlockText")}</p>
        <label class="field">
          {t("backup.lock.password")}
          <input class="ui-input" type="password" autocomplete="current-password" bind:value={password} disabled={busy} />
        </label>
        <div class="buttons">
          {@render cancel()}
          <button class="ui-btn primary" disabled={busy || !password}>{t("backup.lock.unlockGo")}</button>
        </div>
      </form>
    {/if}
  {/if}
</Dialog>

<style>
  .lock { margin-top: 16px; padding-top: 16px; border-top: 1px solid var(--border); display: grid; gap: 10px; }
  .row { gap: 10px; }
  .grow { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .small { font-size: 12px; line-height: 1.5; }
  .warn { color: var(--warn-fg); }
  .line { margin: 0; }
  .line.error { color: var(--err-fg); }
  h2 { margin-top: 0; }
  .field { display: flex; flex-direction: column; gap: 4px; font-weight: 500; }
  .buttons { display: flex; justify-content: flex-end; gap: 10px; margin-top: 18px; }
</style>
