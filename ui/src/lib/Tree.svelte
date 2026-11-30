<script lang="ts">
  import Icon from './Icon.svelte'
  import type { SvelteSet } from 'svelte/reactivity'
  import type { Node } from './api'
  import { drag, endDrag, type DropZone } from './drag.svelte'
  import { baseName, isWithin, parentOf } from './tree'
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
    onmove: (from: string, folder: string, anchor: string | null, after: boolean) => void
  }
  let { nodes, selected, collapsed, depth = 0, onselect, onnewrequest, onnewfolder, ondelete, onmove }: Props = $props()

  const toggle = (path: string) => (collapsed.has(path) ? collapsed.delete(path) : collapsed.add(path))

  function dragstart(e: DragEvent, node: Node) {
    drag.path = node.path
    e.dataTransfer?.setData('text/plain', node.path)
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move'
  }

  function dragover(e: DragEvent, node: Node) {
    e.stopPropagation()
    const from = drag.path
    if (!from || isWithin(node.path, from)) return
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect()
    const y = (e.clientY - box.top) / box.height
    const zone: DropZone = node.kind === 'folder' ? (y < 0.3 ? 'before' : 'into') : y < 0.5 ? 'before' : 'after'
    e.preventDefault()
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
    if (drag.target?.path !== node.path || drag.target.zone !== zone) drag.target = { path: node.path, zone }
  }

  function drop(e: DragEvent, node: Node) {
    e.preventDefault()
    e.stopPropagation()
    const { path: from, target } = drag
    endDrag()
    if (!from || !target) return
    const zone = target.zone
    if (zone === 'into') onmove(from, node.path, null, false)
    else onmove(from, parentOf(node.path), baseName(node.path), zone === 'after')
  }

  function keyActivate(e: KeyboardEvent, fn: () => void) {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault()
      fn()
    }
  }
</script>

{#each nodes as node (node.path)}
  <div
    class="item"
    class:selected={node.path === selected}
    class:dragging={drag.path === node.path}
    class:drop-before={drag.target?.path === node.path && drag.target.zone === 'before'}
    class:drop-after={drag.target?.path === node.path && drag.target.zone === 'after'}
    class:drop-into={drag.target?.path === node.path && drag.target.zone === 'into'}
    style:padding-left="{6 + depth * 14}px"
    draggable="true"
    role="treeitem"
    aria-selected={node.path === selected}
    tabindex="-1"
    ondragstart={(e) => dragstart(e, node)}
    ondragend={endDrag}
    ondragover={(e) => dragover(e, node)}
    ondrop={(e) => drop(e, node)}
  >
    {#if node.kind === 'folder'}
      <div class="main" role="button" tabindex="0" onclick={() => toggle(node.path)} onkeydown={(e) => keyActivate(e, () => toggle(node.path))}>
        <span class="chevron" class:open={!collapsed.has(node.path)}><Icon name="chevron" size={14} /></span>
        <span class="name">{node.name}</span>
      </div>
      <span class="actions">
        <button class="ghost" title="New request" onclick={() => onnewrequest(node.path)}><Icon name="plus" size={15} /></button>
        <button class="ghost" title="New folder" onclick={() => onnewfolder(node.path)}><Icon name="folder-plus" size={15} /></button>
        <button class="ghost danger" title="Delete folder" onclick={() => ondelete(node)}><Icon name="x" size={15} /></button>
      </span>
    {:else}
      <div class="main" role="button" tabindex="0" onclick={() => onselect(node.path)} onkeydown={(e) => keyActivate(e, () => onselect(node.path))}>
        <span class="method mono m-{node.method}">{node.method === 'DELETE' ? 'DEL' : node.method}</span>
        <span class="name">{node.name}</span>
      </div>
      <span class="actions">
        <button class="ghost danger" title="Delete request" onclick={() => ondelete(node)}><Icon name="x" size={15} /></button>
      </span>
    {/if}
  </div>
  {#if node.kind === 'folder' && !collapsed.has(node.path)}
    <Tree nodes={node.children} {selected} {collapsed} depth={depth + 1} {onselect} {onnewrequest} {onnewfolder} {ondelete} {onmove} />
  {/if}
{/each}

<style>
  .item { display: flex; align-items: center; border-radius: 5px; margin: 0 6px; }
  .item:hover { background: var(--panel-2); }
  .item.selected { background: var(--hover); }
  .item.dragging { opacity: 0.45; }
  .item.drop-before { box-shadow: inset 0 2px 0 var(--accent); }
  .item.drop-after { box-shadow: inset 0 -2px 0 var(--accent); }
  .item.drop-into { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .main { flex: 1; display: flex; align-items: center; gap: 6px; min-width: 0; padding: 4px; cursor: pointer; outline: none; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .chevron { color: var(--muted); transition: transform 0.1s; display: flex; }
  .chevron.open { transform: rotate(90deg); }
  .method { width: 38px; flex-shrink: 0; font-size: 10.5px; font-weight: 700; text-align: right; }
  .actions { display: none; padding-right: 2px; }
  .item:hover .actions { display: flex; }
  .actions button { padding: 3px; }
</style>
