<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { kindForm, type ForgeKind } from "#lib/forge";

  let {
    busy,
    onConnect,
  }: {
    busy: boolean;
    onConnect: (data: {
      kind: ForgeKind;
      baseUrl: string | null;
      username: string | null;
      token: string;
    }) => Promise<boolean>;
  } = $props();

  let kind = $state<ForgeKind>("git-hub");
  let baseUrl = $state("");
  let email = $state("");
  let token = $state("");

  const form = $derived(kindForm[kind]);
  const canConnect = $derived(
    !!token.trim() &&
      (!form.addressRequired || !!baseUrl.trim()) &&
      (!(form.needsEmail || form.needsUsername) || !!email.trim()),
  );

  async function submit() {
    const url = form.addressLabel && baseUrl.trim() ? baseUrl.trim() : null;
    const user = form.needsEmail || form.needsUsername ? email.trim() : null;
    const ok = await onConnect({ kind, baseUrl: url, username: user, token });
    if (ok) {
      token = "";
      baseUrl = "";
      email = "";
    }
  }
</script>

<section class="card form">
  <h2 style="margin-top: 0">{t("forges.connectTitle")}</h2>
  <label>{t("forges.service")}
    <select bind:value={kind}>
      <option value="git-hub">GitHub</option>
      <option value="gitlab">GitLab</option>
      <option value="gitea">Gitea / Forgejo</option>
      <option value="bitbucket">Bitbucket Cloud</option>
      <option value="bitbucket-server">Bitbucket Data Center</option>
      <option value="azure-devops">Azure DevOps</option>
    </select>
  </label>
  {#if form.addressLabel}
    <label>
      {form.addressLabel}
      <input type="text" placeholder={form.addressPlaceholder} bind:value={baseUrl} />
    </label>
  {/if}
  {#if form.needsUsername}
    <label>{t("forges.username")}
      <input type="text" autocomplete="username" placeholder={t("forges.usernamePlaceholder")} bind:value={email} />
    </label>
  {/if}
  {#if form.needsEmail}
    <label>{t("forges.email")}
      <input type="email" autocomplete="username" placeholder={t("forges.emailPlaceholder")} bind:value={email} />
    </label>
  {/if}
  <label>{t("forges.token")}
    <input type="password" autocomplete="off" bind:value={token} />
  </label>
  <p class="muted" style="margin: 0">{form.tokenHint} {t("forges.tokenStored")}</p>
  <p style="margin: 0">
    <button class="primary" onclick={submit} disabled={busy || !canConnect}>
      {t("forges.checkConnect")}
    </button>
  </p>
</section>
