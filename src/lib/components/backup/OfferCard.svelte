<script lang="ts">
  // Fragt nach dem ersten fertigen Produkt einmal, wohin gesichert werden soll
  // (ADR-0132). Danach steht alles unter „Sicherung“.
  import { open as pick } from "@tauri-apps/plugin-dialog";
  import Pointed from "#lib/components/Pointed.svelte";
  import PasswordForm from "#lib/components/backup/PasswordForm.svelte";
  import { backup } from "#lib/backup";
  import { t } from "#lib/i18n/index.svelte";

  let step = $state<"hidden" | "folder" | "password" | "done">("hidden");
  let folder = $state("");
  let sameDrive = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  backup
    .offer()
    .then((open) => open && (step = "folder"))
    .catch(() => {});

  async function attempt(work: () => Promise<void>) {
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

  const choose = () =>
    attempt(async () => {
      const chosen = await pick({ directory: true, title: t("backup.folderPick") });
      if (typeof chosen !== "string") return;
      sameDrive = await backup.setFolder(chosen);
      folder = chosen;
      step = (await backup.overview()).protected ? "done" : "password";
    });

  const decline = () =>
    attempt(async () => {
      await backup.answerOffer();
      step = "hidden";
    });

  const protect = (password: string) =>
    attempt(async () => {
      await backup.protect(password);
      step = "done";
    });
</script>

{#if step !== "hidden"}
  <div class="ui-card">
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    {#if step === "folder"}
      <h2>{t("backup.offer.title")}</h2>
      <p>{t("backup.offer.text")}</p>
      <div class="buttons">
        <button class="ui-btn primary" disabled={busy} onclick={choose}>{t("backup.folderPick")}</button>
        <button class="ui-btn" disabled={busy} onclick={decline}>{t("backup.offer.no")}</button>
      </div>
    {:else}
      {#if sameDrive}
        <div class="notice warn" role="status">
          {t("backup.folderSameDrive")}
          <button class="ui-btn" disabled={busy} onclick={choose}>{t("backup.offer.other")}</button>
        </div>
      {/if}
      {#if step === "password"}
        <h2>{t("backup.offer.lockTitle")}</h2>
        <p>{t("backup.offer.lockText")}</p>
        <PasswordForm {busy} label={t("backup.lock.go")} onSubmit={protect}>
          <button class="ui-btn" type="button" disabled={busy} onclick={() => (step = "done")}>{t("backup.offer.lockNo")}</button>
        </PasswordForm>
      {:else}
        <p class="last" role="status"><Pointed text={t("backup.offer.done", { folder })} /></p>
      {/if}
    {/if}
  </div>
{/if}

<style>
  h2 { font-size: 15px; margin: 0; }
  p { line-height: 1.6; margin: 8px 0 14px; }
  .last { margin: 0; overflow-wrap: anywhere; }
  .buttons { display: flex; flex-wrap: wrap; gap: 10px; }
  .notice { margin: 0 0 14px; }
  .notice.warn { display: grid; gap: 10px; justify-items: start; background: var(--warn-bg); color: var(--warn-fg); }
</style>
