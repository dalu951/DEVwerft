<script lang="ts">
  import { onDestroy } from "svelte";
  import { link, type LinkStatus, type PairingInfo } from "$lib/link";

  let status = $state<LinkStatus | null>(null);
  let pairing = $state<PairingInfo | null>(null);
  let left = $state(0);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busy = $state(false);
  let copied = $state(false);
  let timer: ReturnType<typeof setInterval> | undefined;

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

  async function refresh() {
    const before = status?.devices.length ?? 0;
    status = await link.status();
    // Neues Gerät gekoppelt: QR-Code schließen.
    if (pairing && status.devices.length > before) {
      const device = status.devices[status.devices.length - 1];
      stopPairing();
      notice = `„${device.name}“ ist jetzt gekoppelt.`;
    }
  }

  function stopPairing() {
    pairing = null;
    clearInterval(timer);
  }

  function pair() {
    run(async () => {
      notice = null;
      pairing = await link.pair();
      status = await link.status();
      left = pairing.valid_seconds;
      clearInterval(timer);
      timer = setInterval(() => {
        left -= 1;
        if (left <= 0) {
          stopPairing();
          notice = "Der QR-Code ist abgelaufen. Erstelle bei Bedarf einen neuen.";
        } else if (left % 2 === 0) {
          refresh().catch(() => {});
        }
      }, 1000);
    });
  }

  function cancel() {
    run(async () => {
      await link.cancel();
      stopPairing();
    });
  }

  function remove(id: string, name: string) {
    run(async () => {
      await link.removeDevice(id);
      await refresh();
      notice = `„${name}“ wurde entfernt und getrennt.`;
    });
  }

  async function copy() {
    if (!pairing) return;
    await navigator.clipboard?.writeText(pairing.ticket);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  const date = (s: number) =>
    s ? new Date(s * 1000).toLocaleDateString("de-DE", { day: "numeric", month: "long", year: "numeric" }) : "";

  onDestroy(() => clearInterval(timer));
  run(refresh);
</script>

<header>
  <h1>Handy</h1>
  {#if !pairing}
    <button class="secondary" onclick={pair} disabled={busy}>{busy ? "QR-Code wird erstellt …" : "Handy koppeln …"}</button>
  {/if}
</header>

{#if error}<div class="notice error" role="alert">{error}</div>{/if}
{#if notice}<div class="notice ok" role="status">{notice}</div>{/if}

<p class="muted intro">
  Mit der DEVwerft-App auf dem Handy siehst du unterwegs, woran deine Sitzungen und Feature-Abläufe arbeiten, und
  beantwortest Rückfragen und Freigaben der Agenten. Die Verbindung läuft
  verschlüsselt direkt zwischen deinen Geräten. Dieser Rechner muss dafür eingeschaltet sein.
</p>

{#if pairing}
  <section class="card pairing" aria-label="Handy koppeln">
    <div class="qr" aria-label="QR-Code zum Koppeln">{@html pairing.qr_svg}</div>
    <div class="steps">
      <h2 style="margin-top: 0">Handy koppeln</h2>
      <ol>
        <li>Öffne DEVwerft auf dem Handy.</li>
        <li>Tippe auf „Mit Desktop koppeln“ und scanne den Code.</li>
        <li>Fertig. Das Handy erscheint unten in der Liste.</li>
      </ol>
      <p class="muted">
        Kein Scanner zur Hand? Kopiere den Kopplungstext und füge ihn in der App ein.
      </p>
      <div class="row">
        <button class="secondary" onclick={copy}>{copied ? "Kopiert" : "Kopplungstext kopieren"}</button>
        <button class="secondary" onclick={cancel} disabled={busy}>Abbrechen</button>
      </div>
      <p class="muted small">
        Gültig noch {Math.floor(left / 60)}:{String(left % 60).padStart(2, "0")} Minuten, nur für ein Gerät.
      </p>
    </div>
  </section>
{/if}

<h2>Gekoppelte Geräte</h2>
<section class="card">
  {#if status?.devices.length}
    <ul class="devices">
      {#each status.devices as d (d.id)}
        <li>
          <div>
            <strong>{d.name}</strong>
            <span class="muted small">seit {date(d.paired_at)}</span>
          </div>
          <button class="secondary" onclick={() => remove(d.id, d.name)} disabled={busy}>Entfernen</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="muted empty" style="padding: 24px">Noch kein Handy gekoppelt.</p>
  {/if}
</section>
{#if status}
  <p class="muted small">
    {status.running ? `„${status.desktop}“ ist für gekoppelte Geräte erreichbar.` : `„${status.desktop}“ ist noch nicht erreichbar.`}
  </p>
{/if}

<style>
  .intro { max-width: 640px; margin-top: 0; }
  .pairing { display: grid; grid-template-columns: 260px 1fr; gap: 24px; align-items: start; max-width: 760px; }
  .qr { background: #fff; border-radius: 12px; padding: 8px; line-height: 0; }
  .qr :global(svg) { width: 100%; height: auto; }
  .steps ol { padding-left: 20px; line-height: 1.8; margin: 0 0 12px; }
  .small { font-size: 12px; }
  ul.devices { list-style: none; margin: 0; padding: 0; }
  ul.devices li { display: flex; justify-content: space-between; align-items: center; padding: 10px 0; border-bottom: 1px solid #f4f4f5; }
  ul.devices li:last-child { border-bottom: 0; }
  ul.devices li div { display: grid; gap: 2px; }
  @media (prefers-color-scheme: dark) {
    ul.devices li { border-color: #27272a; }
  }
</style>
