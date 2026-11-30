<script lang="ts">
  import type { Snippet } from 'svelte'
  import { dismiss } from './dismiss'

  interface Props {
    open: boolean
    trigger: Snippet
    children: Snippet
    /** Take the remaining width of a flex row. */
    grow?: boolean
  }
  let { open = $bindable(), trigger, children, grow = false }: Props = $props()
</script>

<!-- Dismissal covers the trigger too, so clicking it toggles instead of closing and reopening. -->
<div class="popover" class:grow {@attach open && dismiss(() => (open = false))}>
  {@render trigger()}
  {#if open}<div class="menu">{@render children()}</div>{/if}
</div>

<style>
  .popover { position: relative; display: flex; }
  .grow { flex: 1; min-width: 0; }
</style>
