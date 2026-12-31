<script lang="ts">
  // Warnt dort, wo ein Bau beginnt, bevor die Festplatte voll ist (ADR-0148).
  import { formatBytes } from "#lib/backup";
  import Pointed from "#lib/components/Pointed.svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { spaceApi, type Room } from "#lib/space";

  let { project = null }: { project?: string | null } = $props();

  const EVERY = 60_000;
  let room = $state<Room | null>(null);

  $effect(() => {
    const place = project;
    let current = true;
    // Ohne Antwort gibt es keine Warnung, der Bau selbst geht davon nicht aus.
    const look = () =>
      spaceApi.room(place).then(
        (found) => current && (room = found),
        () => {},
      );
    look();
    const timer = setInterval(look, EVERY);
    return () => {
      current = false;
      clearInterval(timer);
    };
  });
</script>

{#if room?.tight}
  <div class="notice warn" role="status"><Pointed text={t("space.low", { free: formatBytes(room.free) })} /></div>
{/if}
