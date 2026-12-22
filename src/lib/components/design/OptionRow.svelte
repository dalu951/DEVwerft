<script lang="ts" generics="T extends string | number">
  // Eine Zeile mit wenigen festen Möglichkeiten.
  let {
    label,
    options,
    value,
    text,
    onChange,
  }: { label: string; options: readonly T[]; value: T; text: (option: T) => string; onChange: (option: T) => void } = $props();
</script>

<div class="row">
  <span class="label">{label}</span>
  <div class="options" role="radiogroup" aria-label={label}>
    {#each options as option (option)}
      <button type="button" role="radio" aria-checked={value === option} class:on={value === option} onclick={() => onChange(option)}>
        {text(option)}
      </button>
    {/each}
  </div>
</div>

<style>
  .row { display: flex; flex-direction: column; align-items: stretch; gap: 6px; }
  .label { font-weight: 500; font-size: 13px; }
  .options { display: flex; flex-wrap: wrap; gap: 4px; }
  button {
    all: unset; box-sizing: border-box; padding: 5px 11px; font-size: 13px; border-radius: 8px; cursor: pointer;
    border: 1px solid var(--border); background: var(--surface);
  }
  button:hover { border-color: var(--text-subtle); }
  button.on { background: var(--primary-bg); color: var(--primary-fg); border-color: var(--primary-bg); }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
