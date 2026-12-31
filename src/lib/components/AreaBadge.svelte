<script lang="ts" module>
  export interface Badge {
    count: number;
    kind: "waiting" | "unsaved" | "running";
    title?: string;
  }
</script>

<script lang="ts">
  let { count, kind, title }: Badge = $props();
</script>

<span class="count {kind}" {title}>{count}</span>

<style>
  .count { font-size: 11px; font-weight: 600; min-width: 18px; height: 18px; padding: 0 5px; box-sizing: border-box; border-radius: 999px; display: grid; place-items: center; }
  .running { background: var(--ok-bg); color: var(--ok-fg); }
  .unsaved { background: var(--accent-soft); color: var(--accent); }
  .waiting { background: var(--warn-bg); color: var(--warn-fg); }
</style>
