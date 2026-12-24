<script lang="ts">
  import { parseMarkdown, type InlineNode } from "#lib/markdown";

  let { text }: { text: string } = $props();
  const blocks = $derived(parseMarkdown(text));
</script>

{#snippet inlineNodes(nodes: InlineNode[])}
  {#each nodes as node, i (i)}
    {#if node.type === "text"}
      {node.text}
    {:else if node.type === "strong"}
      <strong>{@render inlineNodes(node.children)}</strong>
    {:else if node.type === "em"}
      <em>{@render inlineNodes(node.children)}</em>
    {:else if node.type === "code"}
      <code>{node.text}</code>
    {:else if node.type === "link"}
      <a href={node.href} target="_blank" rel="noopener noreferrer">{node.label}</a>
    {/if}
  {/each}
{/snippet}

<article class="md-preview">
  {#each blocks as block, idx (idx)}
    {#if block.type === "heading"}
      {#if block.level === 1}
        <h1>{@render inlineNodes(block.children)}</h1>
      {:else if block.level === 2}
        <h2>{@render inlineNodes(block.children)}</h2>
      {:else if block.level === 3}
        <h3>{@render inlineNodes(block.children)}</h3>
      {:else}
        <h4>{@render inlineNodes(block.children)}</h4>
      {/if}
    {:else if block.type === "paragraph"}
      <p>{@render inlineNodes(block.children)}</p>
    {:else if block.type === "code"}
      <pre><code>{block.text}</code></pre>
    {:else if block.type === "quote"}
      <blockquote>{@render inlineNodes(block.children)}</blockquote>
    {:else if block.type === "list"}
      {#if block.ordered}
        <ol>
          {#each block.items as item, j (j)}<li>{@render inlineNodes(item)}</li>{/each}
        </ol>
      {:else}
        <ul>
          {#each block.items as item, j (j)}<li>{@render inlineNodes(item)}</li>{/each}
        </ul>
      {/if}
    {:else if block.type === "hr"}
      <hr />
    {/if}
  {/each}
</article>

<style>
  .md-preview {
    padding: 18px 24px;
    overflow: auto;
    height: 100%;
    box-sizing: border-box;
    line-height: 1.6;
    font-size: 14px;
  }
  .md-preview h1 { font-size: 1.6em; margin: 0.2em 0 0.6em; }
  .md-preview h2 { font-size: 1.35em; margin: 1em 0 0.4em; }
  .md-preview h3 { font-size: 1.15em; margin: 0.8em 0 0.3em; }
  .md-preview p { margin: 0 0 0.8em; }
  .md-preview code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    background: #f4f4f5;
    padding: 1px 5px;
    border-radius: 4px;
    font-size: 0.92em;
  }
  .md-preview pre {
    background: #f4f4f5;
    padding: 12px 14px;
    border-radius: 8px;
    overflow-x: auto;
  }
  .md-preview pre code { background: transparent; padding: 0; }
  .md-preview blockquote {
    border-left: 3px solid #d4d4d8;
    margin: 0 0 0.8em;
    padding: 2px 12px;
    color: var(--text-soft);
  }
  .md-preview hr { border: 0; border-top: 1px solid #e4e4e7; margin: 16px 0; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .md-preview code, :global(:root:not([data-theme="light"])) .md-preview pre { background: #27272a; }
    :global(:root:not([data-theme="light"])) .md-preview blockquote { border-color: #3f3f46; color: var(--text-muted); }
    :global(:root:not([data-theme="light"])) .md-preview hr { border-color: #27272a; }
  }
  :global(:root[data-theme="dark"]) .md-preview code, :global(:root[data-theme="dark"]) .md-preview pre { background: #27272a; }
  :global(:root[data-theme="dark"]) .md-preview blockquote { border-color: #3f3f46; color: var(--text-muted); }
  :global(:root[data-theme="dark"]) .md-preview hr { border-color: #27272a; }
</style>
