<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { t } from "#lib/i18n/index.svelte";
  import type { ProjectView } from "#lib/projects.svelte";
  import { protection, sandboxApi, withFolder, type ProjectSandbox, type SandboxStatus } from "#lib/sandbox";

  let { project }: { project: ProjectView | null } = $props();

  let status = $state<SandboxStatus | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  const info = $derived(status ? protection(status) : null);
  const settings = $derived(status?.project ?? null);

  $effect(() => {
    const path = project?.path ?? null;
    let stale = false;
    status = null;
    error = null;
    sandboxApi
      .status(path)
      .then((s) => {
        if (!stale) status = s;
      })
      .catch((err) => {
        if (!stale) error = String(err);
      });
    return () => {
      stale = true;
    };
  });

  async function save(next: ProjectSandbox) {
    if (!project || !status) return;
    const path = project.path;
    busy = true;
    error = null;
    try {
      const saved = await sandboxApi.save(path, next);
      if (project?.path === path && status) status = { ...status, project: saved };
    } catch (err) {
      error = String(err);
      // Häkchen auf den gespeicherten Stand zurücksetzen.
      if (status) status = { ...status, project: settings && { ...settings } };
    } finally {
      busy = false;
    }
  }

  async function addFolder() {
    const chosen = await open({ directory: true });
    if (typeof chosen === "string" && settings) await save(withFolder(settings, chosen));
  }
</script>

<section class="ui-card" aria-labelledby="protection-title">
  <div class="head">
    <strong id="protection-title">{t("sandbox.title")}</strong>
    {#if info}<span class="ui-badge {info.tone}">{t(info.label)}</span>{/if}
  </div>
  {#if info}<p class="ui-muted small">{t(info.text)}</p>{/if}
  {#if error}<p class="ui-badge ui-err error" role="alert">{error}</p>{/if}
  {#if project && settings}
    {#key settings}
      <label class="toggle">
        <input
          type="checkbox"
          checked={settings.enabled}
          disabled={busy}
          onchange={(e) => save({ ...settings, enabled: e.currentTarget.checked })}
        />
        <span>
          {t("sandbox.toggle", { name: project.name })}
          <span class="ui-muted small block">{t("sandbox.toggleHint")}</span>
        </span>
      </label>
    {/key}
    {#if settings.enabled && status?.level !== "limited"}
      <details open={settings.folders.length > 0}>
        <summary class="ui-muted small">{t("sandbox.folders")}</summary>
        <p class="ui-muted small">{t("sandbox.foldersHint")}</p>
        {#if settings.folders.length > 0}
          <ul>
            {#each settings.folders as folder (folder.path)}
              <li>
                <span class="path" title={folder.path}>{folder.path}</span>
                <label class="small">
                  <input
                    type="checkbox"
                    checked={folder.write}
                    disabled={busy}
                    onchange={(e) =>
                      save({
                        ...settings,
                        folders: settings.folders.map((f) =>
                          f.path === folder.path ? { ...f, write: e.currentTarget.checked } : f,
                        ),
                      })}
                  />
                  {t("sandbox.write")}
                </label>
                <button
                  class="ui-btn"
                  disabled={busy}
                  aria-label={t("sandbox.removeNamed", { path: folder.path })}
                  onclick={() =>
                    save({ ...settings, folders: settings.folders.filter((f) => f.path !== folder.path) })}
                  >{t("sandbox.remove")}</button
                >
              </li>
            {/each}
          </ul>
        {/if}
        <button class="ui-btn" disabled={busy} onclick={addFolder}>{t("sandbox.addFolder")}</button>
      </details>
    {/if}
  {/if}
</section>

<style>
  section { margin-top: 16px; padding: 14px 16px; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  p { margin: 6px 0 0; line-height: 1.5; }
  .small { font-size: 12px; }
  .block { display: block; margin-top: 2px; }
  .error { display: block; white-space: pre-wrap; }
  .toggle { display: flex; gap: 10px; align-items: flex-start; margin-top: 12px; cursor: pointer; }
  details { margin-top: 12px; }
  summary { cursor: pointer; }
  ul { list-style: none; margin: 8px 0; padding: 0; display: grid; gap: 8px; }
  li { display: flex; align-items: center; gap: 12px; }
  li label { display: flex; align-items: center; gap: 6px; white-space: nowrap; }
  .path { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  details > .ui-btn { margin-top: 8px; }
</style>
