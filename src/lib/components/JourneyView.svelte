<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // „Mein Produkt“ (ADR-0039): von der Idee zum gepflegten Produkt. Entweder
  // das Formular für eine neue Idee oder der Stand des laufenden Wegs.
  import { listen } from "@tauri-apps/api/event";
  import NewIdea from "#lib/components/journey/NewIdea.svelte";
  import Product from "#lib/components/journey/Product.svelte";
  import { journeyApi, type JourneyState, type Live } from "#lib/journey";
  import type { ProjectView, Section } from "#lib/projects.svelte";
  import { t } from "#lib/i18n/index.svelte";

  let {
    project,
    onNavigate,
  }: {
    project: ProjectView | null;
    onNavigate: (section: Section | "Einrichtung" | "Modelle") => void;
  } = $props();

  let view = $state<JourneyState | null>(null);
  let loaded = $state(false);
  let error = $state<string | null>(null);

  async function load() {
    try {
      view = project ? await journeyApi.get(project.path) : null;
      error = null;
    } catch (err) {
      error = String(err);
    } finally {
      loaded = true;
    }
  }

  $effect(() => {
    load();
    const path = project?.path;
    if (!path) return;
    const stops = [
      listen<string>("journey-changed", (e) => {
        if (e.payload === path) load();
      }),
      listen<[string, Live | null]>("journey-live", (e) => {
        if (e.payload[0] === path && e.payload[1] && view) view.live = e.payload[1];
      }),
    ];
    return () => stops.forEach((stop) => stop.then((off) => off()).catch(() => {}));
  });
</script>

{#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
{#if !loaded}
  <p class="muted">{t("common.loading")}</p>
{:else if view && project}
  <Product bind:view path={project.path} {onNavigate} />
{:else}
  <NewIdea {project} onStarted={load} {onNavigate} />
{/if}
