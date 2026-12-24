<script lang="ts">
  import { companion, type PausedWork } from "#lib/companion";
  import { pauseText } from "#lib/feed";
  import { t } from "#lib/i18n/index.svelte";

  // Arbeit, die an einer Nutzungsgrenze steht: wann es weitergeht (ADR-0103).
  let {
    pause,
    online,
    canResume,
    named = false,
    onresumed,
  }: {
    pause: PausedWork;
    online: boolean;
    /** Am Rechner freigegeben. */
    canResume: boolean;
    /** Nennt auch Auftrag und Projekt. */
    named?: boolean;
    onresumed: (id: string) => void;
  } = $props();

  let now = $state(Date.now() / 1000);
  let busy = $state(false);
  let error = $state<string | null>(null);
  $effect(() => {
    const timer = setInterval(() => (now = Date.now() / 1000), 15_000);
    return () => clearInterval(timer);
  });
  const text = $derived(pauseText(pause, canResume, now));

  async function resume() {
    busy = true;
    error = null;
    try {
      await companion.ask({ what: "resume", id: pause.id, text: t("resume.text") });
      onresumed(pause.id);
    } catch (err) {
      error = String(err).replace(/^Error: /, "");
    } finally {
      busy = false;
    }
  }
</script>

<section class="pause" aria-label={named ? `${text.title}: ${pause.task}` : text.title}>
  <div role="status">
    <strong>{text.title}</strong>
    {#if named}<p class="task">{pause.task} · {pause.project}</p>{/if}
    <p class="muted">{text.hint}</p>
    {#if !canResume}<p class="muted">{t("mobile.resumeOff")}</p>{/if}
  </div>
  {#if error}<p class="notice error" role="alert">{error}</p>{/if}
  {#if canResume}
    <button class="ui-btn" onclick={resume} disabled={!online || busy}>{t("mobile.resumeNow")}</button>
  {/if}
</section>

<style>
  .pause { display: grid; gap: 12px; margin-top: 12px; padding: 14px 16px; border: 1px solid var(--border); border-radius: 14px; background: var(--surface); }
  p { margin: 4px 0 0; font-size: 12.5px; line-height: 1.5; overflow-wrap: anywhere; }
  .task { font-size: 14px; }
  button { justify-self: start; min-height: 44px; }
</style>
