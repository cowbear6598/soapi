<script lang="ts">
  import type { Snippet } from 'svelte'

  interface Props {
    open: boolean
    trigger: Snippet
    children: Snippet
    /** Take the remaining width of a flex row. */
    grow?: boolean
  }
  let { open = $bindable(), trigger, children, grow = false }: Props = $props()

  let root: HTMLDivElement

  $effect(() => {
    if (!open) return
    const onpointer = (e: PointerEvent) => !root.contains(e.target as Node) && (open = false)
    const onkey = (e: KeyboardEvent) => e.key === 'Escape' && (open = false)
    window.addEventListener('pointerdown', onpointer)
    window.addEventListener('keydown', onkey)
    return () => {
      window.removeEventListener('pointerdown', onpointer)
      window.removeEventListener('keydown', onkey)
    }
  })
</script>

<div class="popover" class:grow bind:this={root}>
  {@render trigger()}
  {#if open}<div class="menu">{@render children()}</div>{/if}
</div>

<style>
  .popover { position: relative; display: flex; }
  .grow { flex: 1; min-width: 0; }
</style>
