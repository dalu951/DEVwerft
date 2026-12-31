<script lang="ts">
  import Pointed from "#lib/components/Pointed.svelte";
  // Konto und Regel je Agent, dazu das Modell für Läufe ohne Aufsicht (ADR-0081).
  import { formatDate, t } from "#lib/i18n/index.svelte";
  import { agentName, loginLabel, logins, ruleText, type Standing } from "#lib/logins";
  import { harnessApis, type ModelSettings } from "#lib/models";

  let { settings, onChanged }: { settings: ModelSettings; onChanged: () => Promise<void> } = $props();

  let list = $state<Standing[] | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    // Ein anderes Modell ist ein anderes Konto.
    void settings;
    let stale = false;
    logins
      .view()
      .then((found) => {
        if (!stale) list = found;
      })
      .catch((err) => {
        if (!stale) error = String(err);
      });
    return () => {
      stale = true;
    };
  });

  async function choose(agent: Standing, id: string) {
    busy = true;
    error = null;
    try {
      await logins.useAlone(agent.kind, id || null);
      await onChanged();
    } catch (err) {
      error = String(err);
    } finally {
      busy = false;
    }
  }
</script>

<section class="ui-card" aria-labelledby="accounts-title">
  <h2 id="accounts-title">{t("logins.title")}</h2>
  <p class="ui-muted">{t("logins.intro")}</p>
  {#if error}<div class="notice error" role="alert"><Pointed text={error} /></div>{/if}
  {#if !list && !error}
    <p class="ui-muted">{t("logins.loading")}</p>
  {:else if list?.length === 0}
    <p class="ui-muted">{t("logins.none")}</p>
  {:else if list}
    <ul>
      {#each list as agent (agent.kind)}
        <li>
          <div class="head">
            <strong>{agentName(agent.kind)}</strong>
            <span>{loginLabel(agent.login)}</span>
            <span class="ui-badge {agent.alone || agent.instead ? 'ui-ok' : 'ui-warn'}">
              {t(agent.alone ? "logins.free" : agent.instead ? "logins.detour" : "logins.attended")}
            </span>
          </div>
          <p>
            {ruleText(agent)}
            {#if agent.source && agent.checked}
              <a href={agent.source} target="_blank" rel="noreferrer">{t("logins.source", { date: formatDate(new Date(`${agent.checked}T12:00`)) })}</a>
            {/if}
          </p>
          {#if !agent.alone}
            {#if agent.choices.length}
              <label>
                {t("logins.instead")}
                <select
                  class="ui-input"
                  aria-label={t("logins.insteadFor", { agent: agentName(agent.kind) })}
                  value={settings.alone?.[agent.kind] ?? ""}
                  disabled={busy}
                  onchange={(e) => choose(agent, e.currentTarget.value)}
                >
                  <option value="">{t("logins.never")}</option>
                  {#each agent.choices as choice (choice.id)}<option value={choice.id}>{choice.name}</option>{/each}
                </select>
              </label>
            {:else}
              <p class="ui-muted">{t(harnessApis[agent.kind].length ? "logins.noChoice" : "logins.useKey", { agent: agentName(agent.kind) })}</p>
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  section { margin: 16px 0; }
  h2 { margin: 0 0 6px; }
  p { margin: 0; line-height: 1.5; font-size: 13px; }
  a { color: inherit; }
  ul { list-style: none; margin: 12px 0 0; padding: 0; }
  li { display: grid; gap: 6px; padding: 12px 0; border-top: 1px solid var(--border-subtle); }
  .head { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 10px; }
  label { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; font-size: 13px; font-weight: 500; }
  select { width: auto; max-width: 100%; }
</style>
