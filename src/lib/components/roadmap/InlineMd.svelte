<script lang="ts">
  // Rendert Inline-Markdown als Svelte-Knoten ohne rohe HTML-Einfügung (XSS-sicher).
  import { getContext } from "svelte";
  import { openInEditor } from "#lib/files.svelte";
  import { parseInlineMd, type InlineMdNode } from "./inlineMd";

  let { text }: { text: string } = $props();
  /** Ordner des Projekts, in dem verlinkte Dateien liegen. Setzt `Overview`. */
  const project = getContext<() => string>("roadmap-project");
  const nodes = $derived(parseInlineMd(text));
</script>

{#snippet renderNodes(items: InlineMdNode[])}
  {#each items as node, i (i)}
    {#if node.type === "text"}
      {node.text}
    {:else if node.type === "strong"}
      <strong>{@render renderNodes(node.children)}</strong>
    {:else if node.type === "em"}
      <em>{@render renderNodes(node.children)}</em>
    {:else if node.type === "del"}
      <s>{@render renderNodes(node.children)}</s>
    {:else if node.type === "code"}
      <code>{node.text}</code>
    {:else if node.type === "file"}
      <button class="file" title={node.path} onclick={() => openInEditor(project(), node.path)}>{node.label}</button>
    {:else if node.type === "link"}
      {#if node.external}
        <a href={node.href} target="_blank" rel="noopener noreferrer">{node.label}</a>
      {:else}
        <a href={node.href}>{node.label}</a>
      {/if}
    {/if}
  {/each}
{/snippet}

{@render renderNodes(nodes)}

<style>
  .file { all: unset; cursor: pointer; color: var(--accent); text-decoration: underline; }
  .file:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 4px; }
</style>
