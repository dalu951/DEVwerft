<script lang="ts">
  // Was Menschen im veröffentlichten Produkt melden (ADR-0154). Erst der Klick
  // auf „Als Wunsch übernehmen“ bringt eine Meldung zum Agenten.
  import { untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import Dictate from "#lib/components/Dictate.svelte";
  import HiddenNotes from "#lib/components/HiddenNotes.svelte";
  import Pointed from "#lib/components/Pointed.svelte";
  import { mergeHidden, type Hidden } from "#lib/foreign";
  import { t } from "#lib/i18n/index.svelte";
  import { inbox } from "#lib/inbox.svelte";
  import type { JourneyState } from "#lib/journey";
  import { topicText, uptimeApi, type Topic } from "#lib/uptime";

  let { path, onView }: { path: string; onView: (view: JourneyState) => void } = $props();

  const SHOWN = 5;

  let topics = $state<Topic[]>([]);
  /** Eigene Worte je Gruppe, nach ihrer ältesten Meldung. */
  let notes = $state<Record<string, string>>({});
  let busy = $state(false);
  let noted = $state(false);
  let error = $state<string | null>(null);
  let card = $state<HTMLElement | null>(null);
  let title = $state<HTMLElement | null>(null);
  const wanted = untrack(() => inbox.take(path, ["reports"]));

  /** Kommt eine Meldung dazu, bleibt die älteste dieselbe. */
  const key = (topic: Topic) => topic.reports[topic.reports.length - 1].id;
  const hidden = (topic: Topic) => topic.reports.reduce<Hidden[]>((all, r) => mergeHidden(all, r.hidden), []);

  // Vom Posteingang aus gleich zur richtigen Stelle.
  $effect(() => {
    if (wanted && card) card.scrollIntoView({ block: "center" });
  });

  async function load(project: string) {
    try {
      const { reports } = await uptimeApi.get(project);
      if (project === path) topics = reports;
    } catch (err) {
      error = String(err);
    }
  }

  $effect(() => {
    const project = path;
    untrack(() => load(project));
    const stop = listen<string>("uptime-changed", (e) => {
      if (e.payload === project) load(project);
    });
    return () => void stop.then((off) => off()).catch(() => {});
  });

  async function act(topic: Topic, work: (ids: string[]) => Promise<unknown>, done: boolean) {
    busy = true;
    error = null;
    noted = false;
    try {
      await work(topic.reports.map((r) => r.id));
      noted = done;
      delete notes[key(topic)];
      await load(path);
      // Der gedrückte Knopf ist weg, der Fokus soll es nicht sein.
      title?.focus();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }

  const wish = (topic: Topic) =>
    act(
      topic,
      async (ids) => {
        const view = await uptimeApi.wishReports(path, ids, notes[key(topic)] ?? "");
        if (view) onView(view);
      },
      true,
    );
</script>

{#if topics.length || noted || error}
  <section class="ui-card" bind:this={card} aria-labelledby="reports-title">
    <h2 id="reports-title" tabindex="-1" bind:this={title}>{t("uptime.reports.title")}</h2>
    {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
    {#if noted}<div class="notice info" role="status">{t("uptime.report.noted")}</div>{/if}
    {#if topics.length}
      <p class="ui-muted">{t("uptime.reports.intro")}</p>
      <ul>
        {#each topics as topic (key(topic))}
          <li>
            <span class="ui-muted small">{topicText(topic)}</span>
            {#each topic.reports.slice(0, SHOWN) as report (report.id)}<blockquote>{report.text}</blockquote>{/each}
            {#if topic.reports.length > SHOWN}<span class="ui-muted small">{t("uptime.more", { count: topic.reports.length - SHOWN })}</span>{/if}
            <HiddenNotes items={hidden(topic)} />
            <label for="report-{key(topic)}">{t("uptime.report.note")}</label>
            <Dictate bind:value={() => notes[key(topic)] ?? "", (text) => (notes[key(topic)] = text)}>
              <textarea id="report-{key(topic)}" rows="2" maxlength="2000" bind:value={() => notes[key(topic)] ?? "", (text) => (notes[key(topic)] = text)}></textarea>
            </Dictate>
            <div class="row">
              <button class="ui-btn primary" onclick={() => wish(topic)} disabled={busy}>{t("uptime.report.wish")}</button>
              <button class="ui-btn" onclick={() => act(topic, (ids) => uptimeApi.settleReports(path, ids), false)} disabled={busy}>{t("uptime.report.settle")}</button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

<style>
  h2 { font-size: 15px; margin: 0; }
  p { margin: 8px 0 0; line-height: 1.55; }
  .notice { margin: 10px 0 0; }
  .notice.info { background: var(--accent-soft); }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: flex; flex-direction: column; gap: 8px; padding: 14px 0; }
  li + li { border-top: 1px solid var(--border); }
  li:last-child { padding-bottom: 0; }
  blockquote { margin: 0; padding: 2px 0 2px 12px; border-left: 3px solid var(--border); line-height: 1.5; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  label { font-weight: 500; font-size: 13px; }
  .small { font-size: 12px; }
  .row { display: flex; gap: 8px; flex-wrap: wrap; }
</style>
