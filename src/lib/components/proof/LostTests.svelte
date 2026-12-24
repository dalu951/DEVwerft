<script lang="ts">
  // Sieht einmal nach, ob seit Beginn der Arbeit Tests verloren gingen.
  import { proofApi, type Alarm } from "#lib/proof.svelte";
  import AlarmList from "./AlarmList.svelte";

  let { project }: { project: string } = $props();
  let items = $state<Alarm[]>([]);

  $effect(() => {
    let current = true;
    // Ohne Git-Repository gibt es kein Vorher und damit nichts zu melden.
    proofApi.look(project).then((look) => current && (items = look?.alarms ?? []), () => {});
    return () => void (current = false);
  });
</script>

<AlarmList {items} />
