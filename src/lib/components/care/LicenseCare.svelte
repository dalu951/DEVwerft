<script lang="ts">
  // Lizenzen der verwendeten Pakete (ADR-0131). Ein Hinweis, er blockiert nichts.
  import { untrack } from "svelte";
  import { save } from "@tauri-apps/plugin-dialog";
  import Pointed from "#lib/components/Pointed.svelte";
  import { uncheckedText } from "#lib/care";
  import { t } from "#lib/i18n/index.svelte";
  import { licenses, licenseSummary, licenseText, type Licenses, type SavedTexts } from "#lib/licenses";

  let { repo }: { repo: string } = $props();

  let found = $state<Licenses | null>(null);
  let saved = $state<SavedTexts | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const groups = $derived(
    found
      ? [
          { key: "duties", title: t("license.dutiesTitle"), text: t("license.dutiesText"), list: found.duties },
          { key: "unclear", title: t("license.unclearTitle"), text: t("license.unclearText"), list: found.unclear },
        ].filter((group) => group.list.length)
      : [],
  );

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

  const check = () => run(async () => void (found = await licenses.check(repo)));

  const store = () =>
    run(async () => {
      saved = null;
      const target = await save({
        title: t("license.save"),
        defaultPath: "third-party-licenses.txt",
        filters: [{ name: t("license.kind"), extensions: ["txt"] }],
      });
      if (target) saved = await licenses.saveTexts(repo, target);
    });

  $effect(() => {
    void repo;
    untrack(check);
  });
</script>

<h2>{t("license.title")}</h2>
<section class="card">
  {#if error}<p class="error" role="alert"><Pointed text={error} /></p>{/if}
  <div class="head">
    <div>
      <strong>{found ? licenseSummary(found) : error ? t("license.failed") : t("license.checking")}</strong>
      {#if found?.fine}<p class="muted">{t("license.fine", { count: found.fine })}</p>{/if}
    </div>
    <div class="actions">
      <button class="secondary" onclick={check} disabled={busy}>{t("care.recheck")}</button>
      <button class="secondary" onclick={store} disabled={busy || !found}>{t("license.save")}</button>
    </div>
  </div>
  {#if saved}
    <p role="status">
      {t("license.saved", { count: saved.found })}
      {#if saved.missing}{t("license.savedMissing", { count: saved.missing })}{/if}
    </p>
  {/if}
  {#each groups as group (group.key)}
    <details>
      <summary>{group.title} ({group.list.length})</summary>
      <p class="muted">{group.text}</p>
      <table>
        <thead><tr><th>{t("deps.colPackage")}</th><th>{t("license.colVersion")}</th><th>{t("license.colLicense")}</th></tr></thead>
        <tbody>
          {#each group.list as entry (entry.ecosystem + entry.name + entry.version)}
            <tr><td class="mono">{entry.name}</td><td class="mono">{entry.version}</td><td>{licenseText(entry)}</td></tr>
          {/each}
        </tbody>
      </table>
    </details>
  {/each}
  {#if found?.unchecked.length}
    <details>
      <summary>{t("license.uncheckedTitle")} ({found.unchecked.length})</summary>
      <ul>
        {#each found.unchecked as open (open.file + open.reason)}<li><code>{open.file}</code>: {uncheckedText(open)}</li>{/each}
      </ul>
    </details>
  {/if}
  <p class="muted small">{t("license.noAdvice")}</p>
</section>

<style>
  section { display: grid; gap: 12px; }
  p { margin: 0; line-height: 1.55; }
  .head { display: flex; justify-content: space-between; align-items: center; gap: 24px; }
  .head p { margin-top: 4px; }
  .actions { display: flex; gap: 8px; flex-shrink: 0; }
  .actions button { white-space: nowrap; }
  summary { cursor: pointer; font-weight: 500; }
  details p { margin: 8px 0; max-width: 640px; }
  table { table-layout: fixed; }
  th:nth-child(1) { width: 40%; }
  th:nth-child(2) { width: 20%; }
  td { overflow-wrap: anywhere; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 12.5px; }
  ul { margin: 6px 0 0; padding-left: 20px; overflow-wrap: anywhere; }
  .small { font-size: 12px; }
  .error { color: var(--err-fg); }
</style>
