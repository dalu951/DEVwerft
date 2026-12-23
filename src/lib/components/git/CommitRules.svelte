<script lang="ts">
  import { commitProblemText, commitRuleNotes, type CommitRules } from "#lib/git";

  // Zeigt vor dem Commit, was das Repository verlangt (ADR-0045).
  let { rules }: { rules: CommitRules } = $props();
  const notes = $derived(commitRuleNotes(rules));
</script>

{#each rules.problems as problem}
  <div class="notice warn" role="status">{commitProblemText(problem)}</div>
{/each}
{#if notes.length}
  <p class="muted">{notes.join(" ")}</p>
{/if}

<style>
  .notice { margin: 8px 0 0; }
  p { margin: 8px 0 0; font-size: 12.5px; }
</style>
