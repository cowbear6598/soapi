<script lang="ts">
  import type { Snippet } from 'svelte'
  import { dismiss } from './dismiss'

  interface Props {
    open: boolean
    trigger: Snippet
    children: Snippet
    /** Take the remaining width of a flex row. */
    grow?: boolean
    /** For triggers at the right of the window, so the menu doesn't run off-screen. */
    alignRight?: boolean
  }
  let { open = $bindable(), trigger, children, grow = false, alignRight = false }: Props = $props()
</script>

<!-- Dismissal covers the trigger too, so clicking it toggles instead of closing and reopening. -->
<div class="popover" class:grow {@attach open && dismiss(() => (open = false))}>
  {@render trigger()}
  {#if open}<div class="menu" class:right={alignRight}>{@render children()}</div>{/if}
</div>

<style>
  .popover { position: relative; display: flex; }
  .grow { flex: 1; min-width: 0; }
  .right { left: auto; right: 0; }
</style>
