<script lang="ts">
  import { t } from "#lib/i18n/index.svelte";
  import { languageLabel } from "./codemirror";

  // Statuszeile unter dem Code-Editor mit Position, Sprache und Speicherhinweis.
  let {
    cursor,
    path,
    lineSeparator,
    notice,
    dirty,
  }: {
    cursor: { line: number; column: number };
    path: string;
    lineSeparator: "\n" | "\r\n";
    notice: string | null;
    dirty: boolean;
  } = $props();
</script>

<footer class="status">
  <span>{t("files.cursor", cursor)}</span>
  <span>{languageLabel(path)}</span>
  <span>{lineSeparator === "\r\n" ? "CRLF" : "LF"}</span>
  <span class="spacer"></span>
  {#if notice}<span class="saved">{notice}</span>{/if}
  {#if dirty}<span class="unsaved">{t("files.unsavedHint")}</span>{/if}
</footer>

<style>
  .status { display: flex; gap: 16px; align-items: center; font-size: 12px; color: var(--text-muted); padding: 5px 14px; border-top: 1px solid var(--border-subtle); flex: none; }
  .spacer { flex: 1; }
  .status .unsaved { color: var(--accent); font-weight: 500; }
  .status .saved { color: var(--ok-fg); }
</style>
