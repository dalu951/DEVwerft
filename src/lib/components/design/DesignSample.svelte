<script lang="ts">
  import { styleAttr } from "#lib/design";
  import { t } from "#lib/i18n/index.svelte";

  // Kleine Beispielseite. Sie nutzt nur die Variablen des Projekts, genau wie
  // die Software des Nutzers.
  let { values, dark = false }: { values: Record<string, string>; dark?: boolean } = $props();
</script>

<div class="sample" style="{styleAttr(values)}; color-scheme: {dark ? 'dark' : 'light'}">
  <div class="top">
    <span class="logo">{t("design.sample.brand")}</span>
    <span class="menu">
      <span class="on">{t("design.sample.nav1")}</span>
      <span>{t("design.sample.nav2")}</span>
      <span>{t("design.sample.nav3")}</span>
    </span>
  </div>
  <div class="page">
    <div class="title">{t("design.sample.title")}</div>
    <p>{t("design.sample.text")} <span class="link">{t("design.sample.link")}</span></p>
    <div class="buttons">
      <span class="btn main">{t("design.sample.primary")}</span>
      <span class="btn">{t("design.sample.secondary")}</span>
    </div>
    <div class="cards">
      <div class="tile">
        <span class="tile-title">{t("design.sample.card1")}</span>
        <span class="soft">{t("design.sample.card1Text")}</span>
        <span class="tag ok">{t("design.sample.free")}</span>
      </div>
      <div class="tile">
        <span class="tile-title">{t("design.sample.card2")}</span>
        <span class="soft">{t("design.sample.card2Text")}</span>
        <span class="tags"><span class="tag warn">{t("design.sample.few")}</span><span class="tag bad">{t("design.sample.full")}</span></span>
      </div>
    </div>
    <span class="field">{t("design.sample.field")}</span>
  </div>
</div>

<style>
  .sample {
    background: var(--color-bg); color: var(--color-text); font-family: var(--font-body); font-size: var(--text-md);
    line-height: 1.5; transition: background var(--duration-normal), color var(--duration-normal);
  }
  .top {
    display: flex; align-items: center; justify-content: space-between; gap: var(--space-4); flex-wrap: wrap;
    padding: var(--space-3) var(--space-5); background: var(--color-surface); border-bottom: 1px solid var(--color-border);
  }
  .logo { font-family: var(--font-heading); font-weight: 700; font-size: var(--text-lg); }
  .menu { display: flex; gap: var(--space-4); font-size: var(--text-sm); color: var(--color-text-muted); }
  .menu .on { color: var(--color-primary-text); font-weight: 600; }
  .page { padding: var(--space-6) var(--space-5); max-width: var(--layout-width); margin: 0 auto; box-sizing: border-box; }
  .title { font-family: var(--font-heading); font-size: var(--text-2xl); font-weight: 700; line-height: 1.2; }
  p { margin: var(--space-3) 0 var(--space-5); color: var(--color-text-muted); }
  .link { color: var(--color-primary-text); text-decoration: underline; }
  .buttons { display: flex; gap: var(--space-3); flex-wrap: wrap; }
  .btn {
    display: inline-flex; align-items: center; min-height: var(--control-height); padding: 0 var(--space-5); box-sizing: border-box;
    border-radius: var(--radius-md); border: 1px solid var(--color-border); background: var(--color-surface); font-weight: 600;
    transition: background var(--duration-fast), transform var(--duration-fast);
  }
  .btn.main { background: var(--color-primary); color: var(--color-on-primary); border-color: transparent; box-shadow: var(--shadow-sm); }
  .btn.main:hover { background: var(--color-primary-hover); }
  .cards { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: var(--space-4); margin: var(--space-6) 0 var(--space-5); }
  .tile {
    display: flex; flex-direction: column; align-items: flex-start; gap: var(--space-2); padding: var(--space-5);
    background: var(--color-surface); border: 1px solid var(--color-border); border-radius: var(--radius-lg); box-shadow: var(--shadow-md);
  }
  .tile-title { font-family: var(--font-heading); font-size: var(--text-lg); font-weight: 600; }
  .soft { color: var(--color-text-muted); font-size: var(--text-sm); }
  .tags { display: flex; flex-wrap: wrap; gap: var(--space-2); }
  .tag { font-size: var(--text-xs); font-weight: 600; padding: var(--space-1) var(--space-3); border-radius: var(--radius-full); }
  .ok { background: var(--color-success-soft); color: var(--color-success); }
  .warn { background: var(--color-warning-soft); color: var(--color-warning); }
  .bad { background: var(--color-danger-soft); color: var(--color-danger); }
  .field {
    display: flex; align-items: center; min-height: var(--control-height); padding: 0 var(--space-4); box-sizing: border-box;
    border: 1px solid var(--color-border); border-radius: var(--radius-md); background: var(--color-surface); color: var(--color-text-muted);
  }
</style>
