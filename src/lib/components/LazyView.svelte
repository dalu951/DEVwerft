<script lang="ts" generics="T">
  import type { Snippet } from "svelte";
  import { t } from "#lib/i18n/index.svelte";
  import { LazyCache, viewCache } from "#lib/lazy";

  let {
    name,
    load,
    children,
    cache = viewCache,
  }: {
    name: string;
    load: () => Promise<T>;
    children: Snippet<[T]>;
    cache?: LazyCache<unknown>;
  } = $props();

  let loaded = $state.raw<T | undefined>(undefined);
  let error = $state<string | null>(null);
  let attempt = $state(0);

  $effect(() => {
    const key = name;
    const loader = load;
    const store = cache as LazyCache<T>;
    void attempt;

    const cached = store.get(key);
    if (cached !== undefined) {
      loaded = cached;
      error = null;
      return;
    }

    loaded = undefined;
    error = null;
    let alive = true;
    store.load(key, loader).then(
      (value) => {
        if (alive) loaded = value;
      },
      (err) => {
        if (alive) error = String(err);
      },
    );
    return () => {
      alive = false;
    };
  });

  function retry() {
    cache.clear(name);
    attempt++;
  }
</script>

{#if loaded !== undefined}
  <svelte:boundary>
    {@render children(loaded)}
    {#snippet failed(err, reset)}
      <div class="notice error lazy-error" role="alert">
        <span>{String(err)}</span>
        <button class="secondary" onclick={reset}>{t("common.refresh")}</button>
      </div>
    {/snippet}
  </svelte:boundary>
{:else if error}
  <div class="notice error lazy-error" role="alert">
    <span>{error}</span>
    <button class="secondary" onclick={retry}>{t("common.refresh")}</button>
  </div>
{:else}
  <div class="lazy-status ui-muted" role="status">{t("common.loading")}</div>
{/if}

<style>
  .lazy-status { padding: 24px 0; font-size: 13px; }
  .lazy-error { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
</style>
