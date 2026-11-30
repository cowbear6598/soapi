<script lang="ts">
  import Icon from './Icon.svelte'
  import type { SvelteSet } from 'svelte/reactivity'
  import type { Node } from './api'
  import Tree from './Tree.svelte'

  interface Props {
    nodes: Node[]
    selected: string | null
    collapsed: SvelteSet<string>
    depth?: number
    onselect: (path: string) => void
    onnewrequest: (folder: string) => void
    onnewfolder: (parent: string) => void
    ondelete: (node: Node) => void
  }
  let { nodes, selected, collapsed, depth = 0, onselect, onnewrequest, onnewfolder, ondelete }: Props = $props()

  const toggle = (path: string) => (collapsed.has(path) ? collapsed.delete(path) : collapsed.add(path))
</script>

{#each nodes as node (node.path)}
  <div class="item" class:selected={node.path === selected} style:padding-left="{6 + depth * 14}px">
    {#if node.kind === 'folder'}
      <button class="main" onclick={() => toggle(node.path)}>
        <span class="chevron" class:open={!collapsed.has(node.path)}><Icon name="chevron" size={14} /></span>
        <span class="name">{node.name}</span>
      </button>
      <span class="actions">
        <button class="ghost" title="New request" onclick={() => onnewrequest(node.path)}><Icon name="plus" size={15} /></button>
        <button class="ghost" title="New folder" onclick={() => onnewfolder(node.path)}><Icon name="folder-plus" size={15} /></button>
        <button class="ghost danger" title="Delete folder" onclick={() => ondelete(node)}><Icon name="x" size={15} /></button>
      </span>
    {:else}
      <button class="main" onclick={() => onselect(node.path)}>
        <span class="method mono m-{node.method}">{node.method === 'DELETE' ? 'DEL' : node.method}</span>
        <span class="name">{node.name}</span>
      </button>
      <span class="actions">
        <button class="ghost danger" title="Delete request" onclick={() => ondelete(node)}><Icon name="x" size={15} /></button>
      </span>
    {/if}
  </div>
  {#if node.kind === 'folder' && !collapsed.has(node.path)}
    <Tree nodes={node.children} {selected} {collapsed} depth={depth + 1} {onselect} {onnewrequest} {onnewfolder} {ondelete} />
  {/if}
{/each}

<style>
  .item { display: flex; align-items: center; border-radius: 5px; margin: 0 6px; }
  .item:hover { background: var(--panel-2); }
  .item.selected { background: var(--hover); }
  .main { flex: 1; display: flex; align-items: center; gap: 6px; min-width: 0; background: none; border: none; padding: 4px 4px; text-align: left; }
  .main:hover:not(:disabled) { background: none; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chevron { color: var(--muted); transition: transform 0.1s; display: flex; }
  .chevron.open { transform: rotate(90deg); }
  .method { width: 38px; flex-shrink: 0; font-size: 10.5px; font-weight: 700; text-align: right; }
  .actions { display: none; padding-right: 2px; }
  .item:hover .actions { display: flex; }
  .actions button { padding: 3px; }
</style>
